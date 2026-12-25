"use strict";
const test = require("node:test");
const assert = require("node:assert/strict");
const VG = require("../src/view-guard.js");

/* T3: 渲染边界纯谓词（view-guard.js 与 app.js 共用）。 */
test("render boundary: canRedrawReadOnly only allows clean flagged read-only containers", () => {
  const clean = { markedReadOnly: true, markedForm: false, containsForm: false, containsEditable: false, activeInside: false };
  assert.equal(VG.canRedrawReadOnly(clean), true);
  for (const key of ["markedForm", "containsForm", "containsEditable", "activeInside"]) {
    assert.equal(VG.canRedrawReadOnly({ ...clean, [key]: true }), false, `${key} 为 true 时必须拒绝重绘`);
  }
  assert.equal(VG.canRedrawReadOnly({ ...clean, markedReadOnly: false }), false, "未标记只读的容器不得被后台重绘");
  assert.equal(VG.canRedrawReadOnly(null), false);
  assert.equal(VG.canRedrawReadOnly(undefined), false);
});

test("render boundary: canRedrawEditor preserves dirty/active editor unless explicitly forced", () => {
  assert.equal(VG.canRedrawEditor({ force: false, dirty: false, activeInside: false }), true, "干净且非活动可重建");
  assert.equal(VG.canRedrawEditor({ force: false, dirty: true, activeInside: false }), false, "有未保存草稿不得被后台/只读刷新覆盖");
  assert.equal(VG.canRedrawEditor({ force: false, dirty: false, activeInside: true }), false, "焦点仍在编辑区时不得重建");
  assert.equal(VG.canRedrawEditor({ force: true, dirty: true, activeInside: true }), true, "显式确认放弃/保存后允许强制回显磁盘值");
  assert.equal(VG.canRedrawEditor(null), false);
});

const fs = require("node:fs");
const path = require("node:path");
const appSource = fs.readFileSync(path.join(__dirname, "../src/app.js"), "utf8");
function topLevelFunction(name) {
  const start = appSource.indexOf(`function ${name}(`);
  assert.ok(start >= 0, `未找到函数 ${name}`);
  const end = appSource.indexOf("\n}", start);
  assert.ok(end > start, `未找到函数 ${name} 结尾`);
  return appSource.slice(start, end + 2);
}

/* CONTRACT-03: computeSignals finally 只在请求被接受后刷新只读区，不再对当前页无条件整页重绘。 */
test("CONTRACT-03 source: computeSignals only refreshes read-only views for accepted result", () => {
  const fn = topLevelFunction("computeSignals");
  const finallyAt = fn.indexOf("finally");
  assert.ok(finallyAt > 0);
  assert.match(fn.slice(finallyAt), /if \(signalGate\.accept\(req, state\.holdingsRev\)\) \{[\s\S]*?state\.signalsLoading = false;[\s\S]*?refreshSignalReadOnlyViews\(\);[\s\S]*?\}/);
  const tail = fn.slice(finallyAt);
  for (const forbidden of ["renderHoldings(", "renderOverview(", "renderResearch(", "renderReportPage(", ".innerHTML"]) {
    assert.ok(!tail.includes(forbidden), `computeSignals finally 不得直接做 ${forbidden}`);
  }
});

test("CONTRACT-03 source: signal refresh is readonly-only and never redraws research/report/settings", () => {
  const fn = topLevelFunction("refreshSignalReadOnlyViews");
  assert.match(fn, /refreshHoldingsReadOnly\(/);
  assert.match(fn, /currentPage === "overview"/);
  assert.ok(!fn.includes("renderResearch("), "信号完成不得整页重绘 research");
  assert.ok(!fn.includes("renderReportPage("), "信号完成不得重绘 report");
  assert.ok(!fn.includes("refreshAiSettingsReadOnly("), "信号完成不得触碰 AI 设置");
});

test("render boundary source: guarded writer exists and holdings refresh keeps form slots separate", () => {
  assert.match(appSource, /function writeReadOnlyHtml\(el, html(?:, onBeforeWrite)?\)/);
  assert.match(appSource, /VM\.canRedrawReadOnly\(/);
  const fn = topLevelFunction("refreshHoldingsReadOnly");
  assert.ok((fn.match(/renderHoldings\(\)/g) || []).length <= 2, "整页渲染只允许作为缺骨架/加载错误回退");
  assert.match(fn, /if \(state\.holdingsLoadState !== "ready" \|\| state\.holdingsError\)/);
  assert.match(fn, /writeReadOnlyHtml\(\$\("#holdings-summary-slot"\)/);
  assert.ok(!fn.includes("sheet.innerHTML") && !fn.includes("#sheet"), "持仓只读刷新不得触碰编辑弹层");
});

test("render boundary markup: discipline form and research evidence are separate containers", () => {
  assert.match(appSource, /id="discipline-evidence" data-render-readonly/);
  assert.match(appSource, /id="discipline-card" data-render-form/);
  assert.match(appSource, /id="research-workbench"[^>]*data-render-form/);
  assert.match(appSource, /id="research-status-slot"[^>]*data-render-readonly/);
  assert.match(appSource, /id="research-summary-slot"[^>]*data-render-readonly/);
  assert.match(appSource, /id="research-section-readonly" data-render-readonly/);
  const fn = topLevelFunction("refreshResearchReadOnly");
  assert.match(fn, /state\.researchMode === "reports"/);
  assert.match(fn, /writeReadOnlyHtml\(\$\("#research-status-slot"\), pageStatusHtml\(marketStatusModel\(\)\)\)/);
  assert.match(fn, /writeReadOnlyHtml\(\$\("#discipline-evidence"\), rsChecklistEvidenceHtml\(model\)\)/);
  assert.ok(!fn.includes("loadDiscipline"), "后台只读刷新不得重读或重置纪律表单");
  assert.ok(!fn.includes("discipline-body"), "后台只读刷新不得触碰 #discipline-body");
  assert.match(fn, /writeReadOnlyHtml\(\$\("#research-summary-slot"\)/);
  assert.match(fn, /writeReadOnlyHtml\(sectionEl, researchSectionHtml\(model, tab\), \(\) => \{[\s\S]*?state\.idxChart\.dispose\(\)/);
});

test("render boundary source: discipline busy state keeps focus and restores same key after save", () => {
  const fn = topLevelFunction("loadDiscipline");
  assert.match(fn, /disciplineBusy/);
  assert.match(fn, /setBusyButton\(b, true\)/);
  assert.ok(!fn.includes(".disabled = true"), "不得用原生 disabled 令焦点掉到 body");
  assert.match(fn, /loadDiscipline\(\{ focusKey: key \}\)/);
  assert.match(fn, /focusKey/);
});

test("render boundary markup: AI editor is a protected form region and readonly refresh never touches it", () => {
  assert.match(appSource, /id="ai-provider-list" data-render-readonly/);
  assert.match(appSource, /id="ai-provider-editor" data-render-form/);
  const apply = topLevelFunction("applyAiProvidersState");
  assert.match(apply, /VM\.canRedrawEditor\(/);
  assert.match(apply, /dirty: !!state\.aiDirty/);
  assert.match(apply, /force: !!opts\.forceEditor/);
  const ro = topLevelFunction("refreshAiSettingsReadOnly");
  assert.ok(!ro.includes("ai-provider-editor") && !ro.includes("bindAiEditor"), "只读刷新不得重写编辑器");
  assert.match(ro, /writeReadOnlyHtml\(listEl, aiProviderListHtml\(\)\)/);
  const leave = topLevelFunction("confirmLeaveAiDirty");
  assert.match(leave, /discardAiDraft\(\)/);
  assert.match(leave, /forceEditor: true/);
});

test("1.6.0 HS300 UI: readonly evidence tab loads via new command and sync never overwrites forms", () => {
  assert.match(appSource, /\["hs300", "沪深300研究"\]/);
  const load = topLevelFunction("loadHs300Research");
  assert.match(load, /inv\("get_hs300_research", \{\}\)/);
  assert.match(load, /updateHs300ReadOnly\(\)/);
  const update = topLevelFunction("updateHs300ReadOnly");
  assert.match(update, /currentPage !== "research" \|\| state\.researchMode !== "hs300"/);
  assert.match(update, /writeReadOnlyHtml\(el, hs300EvidenceHtml\(\)\)/);
  const sync = topLevelFunction("syncHs300Research");
  assert.match(sync, /inv\("sync_research_data", \{ scope: "hs300" \}\)/);
  assert.match(sync, /aria-disabled/);
  assert.match(sync, /updateHs300ReadOnly|loadHs300Research/);
  const ro = topLevelFunction("refreshResearchReadOnly");
  assert.match(ro, /researchMode === "hs300"\) return true/);
  assert.match(appSource, /id="hs300-controls" data-render-form/);
  assert.match(appSource, /id="hs300-research-readonly" data-render-readonly/);
  assert.match(appSource, /份额变动估算，非官方净流入/);
  assert.match(appSource, /全市场 A 股广度保持 missing/);
  assert.match(appSource, /estimated_net_flow_cny/);
  const adapter = fs.readFileSync(path.join(__dirname, "..", "src", "web-adapter.js"), "utf8");
  assert.match(adapter, /get_hs300_research: \(args\) => demoHs300Evidence\(args\)/);
  assert.match(adapter, /demo: true/);
  assert.match(adapter, /DEMO_PREVIEW_NO_LOCAL_RESEARCH_DB/);
  assert.match(adapter, /sync_research_data: "网页预览不写入本机研究数据库/);
});

test("browse-mode research actions: host-file/write buttons are desktop-only disabled/labelled and click-guarded", () => {
  const pairs = [
    ["rw-import", "import_research_bundle"],
    ["rw-build", "build_research_snapshot"],
    ["rw-generate", "generate_research_report"],
    ["rw-pack", "export_evidence_pack"],
    ["rw-save", "save_research_bundle"],
    ["rw-export", "export_research_bundle"],
    ["rw-fin-parse", "parse_financial_text"],
    ["rw-fin-save", "save_financial_report"],
  ];
  for (const [id, cmd] of pairs) {
    assert.ok(appSource.includes('id="' + id + '"${actionAttrs("' + cmd + '"'), id + " must use actionAttrs(" + cmd + ")");
    assert.ok(appSource.includes(`researchButtonLabel("${cmd}"`), `${id} must use the desktop-only label helper for ${cmd}`);
    assert.ok(appSource.includes(`blockedByDesktopOnly("${cmd}")`), `${id} click handler must guard ${cmd}`);
  }
  assert.match(appSource, /const researchActionPolicy = \(cmd\) => RM\.researchActionPolicy\(RUNTIME, cmd\);/);
  assert.match(appSource, /data-desktop-only="true" title="仅桌面版"/);
  const setBusy = topLevelFunction("setBusyButton");
  assert.match(setBusy, /hasAttribute\("data-desktop-only"\)/);
  assert.match(setBusy, /setAttribute\("aria-disabled", "true"\)/);
  assert.match(appSource, /const blockedByDesktopOnly = \(cmd\) => \{[\s\S]{0,400}?changeStatus\(policy\.label \+ "：该操作依赖本机文件或研报写盘，请在桌面版使用。"/);
});

test("1.6.x SSE50 UI: research subtab uses readonly slot plus separate desktop-only CSV form and T3 guard", () => {
  assert.match(appSource, /\["sse50", "上证50研究"\]/);
  assert.match(appSource, /id="sse50-research-readonly" data-render-readonly/);
  assert.match(appSource, /id="sse50-import-form"[\s\S]{0,120}?data-render-form/);
  assert.match(appSource, /data-sse50-code/);
  assert.match(appSource, /actionAttrs\("preview_sse50_financials_csv"\)/);
  assert.match(appSource, /actionAttrs\("import_sse50_financials_csv"\)/);
  assert.match(appSource, /researchButtonLabel\("preview_sse50_financials_csv", "预览校验"/);
  assert.match(appSource, /researchButtonLabel\("import_sse50_financials_csv", "确认导入"/);
  const load = topLevelFunction("loadSse50Research");
  assert.match(load, /inv\("get_sse50_research"/);
  assert.match(load, /updateSse50ReadOnly\(\)/);
  const update = topLevelFunction("updateSse50ReadOnly");
  assert.match(update, /currentPage !== "research" \|\| state\.researchMode !== "sse50"/);
  assert.match(update, /writeReadOnlyHtml\(el, sse50EvidenceHtml\(\)\)/);
  const ro = topLevelFunction("refreshResearchReadOnly");
  assert.match(ro, /researchMode === "sse50"\) return true/);
  const wire = topLevelFunction("wireSse50Research");
  assert.match(wire, /blockedByDesktopOnly\("preview_sse50_financials_csv"\)/);
  assert.match(wire, /blockedByDesktopOnly\("import_sse50_financials_csv"\)/);
  assert.match(wire, /inv\("preview_sse50_financials_csv"/);
  assert.match(wire, /inv\("import_sse50_financials_csv"/);
  assert.match(wire, /state\.sse50\.preview = /);
  // #sse50-preview-result 位于带 data-render-form 的 #sse50-import-form 内，不再重复标 data-render-form 或外层 aria-live。
  assert.match(appSource, /id="sse50-preview-result">/);
  assert.doesNotMatch(appSource, /id="sse50-preview-result"[^>]*data-render-form/);
  assert.doesNotMatch(appSource, /id="sse50-preview-result"[^>]*aria-live=/);
  const adapter = fs.readFileSync(path.join(__dirname, "..", "src", "web-adapter.js"), "utf8");
  assert.match(adapter, /get_sse50_research: \(args\) => demoSse50Evidence\(args\)/);
  assert.match(adapter, /preview_sse50_financials_csv: "网页预览不能校验本机 CSV 财报/);
  assert.match(adapter, /import_sse50_financials_csv: "网页预览不能导入本机 CSV 财报/);
});

test("P2-16 markup: update and AI sheet bodies keep sticky .sheet-actions contract", () => {
  assert.match(appSource, /<div id="update-sheet-body" class="sheet-body"><\/div>/);
  assert.match(appSource, /<div id="ai-body" class="sheet-body"><\/div>/);
  const layoutCss = fs.readFileSync(path.join(__dirname, "..", "src", "layout.css"), "utf8");
  assert.match(layoutCss, /\.sheet\s*>\s*\.sheet-actions,\s*\.sheet-body\s*>\s*\.sheet-actions\s*\{[\s\S]*?position:\s*sticky;/);
});

test("1.7.0 Overseas UI: readonly evidence tab isolates from A-share refresh and keeps forms separate", () => {
  assert.match(appSource, /\["overseas", "海外观察"\]/);
  const load = topLevelFunction("loadOverseasResearch");
  assert.match(load, /inv\("get_overseas_research", \{\}\)/);
  assert.match(load, /updateOverseasReadOnly\(\)/);
  const update = topLevelFunction("updateOverseasReadOnly");
  assert.match(update, /currentPage !== "research" \|\| state\.researchMode !== "overseas"/);
  assert.match(update, /writeReadOnlyHtml\(el, overseasEvidenceHtml\(\)\)/);
  const ro = topLevelFunction("refreshResearchReadOnly");
  assert.match(ro, /researchMode === "overseas"\) return true/);
  assert.match(appSource, /id="overseas-controls" data-render-form/);
  assert.match(appSource, /id="overseas-research-readonly" data-render-readonly/);
});

test("Daily Report in-app viewer keeps form toolbar separate from readonly body and wires list/read/export", () => {
  assert.match(appSource, /id="report-reader-controls" data-render-form/);
  assert.match(appSource, /id="report-reader-body" data-render-readonly/);
  const loadList = topLevelFunction("loadDailyReportList");
  assert.match(loadList, /inv\("list_daily_reports"\)/);
  const loadDoc = topLevelFunction("loadDailyReportDoc");
  assert.match(loadDoc, /inv\("read_daily_report"/);
  const updateBody = topLevelFunction("updateReportReaderBody");
  assert.match(updateBody, /writeReadOnlyHtml\(body, reportReaderBodyHtml\(\)\)/);
  const wire = topLevelFunction("wireReportPanel");
  assert.match(wire, /inv\("export_daily_report"/);
  assert.match(wire, /downloadDailyReportInBrowser\(/);
  assert.doesNotMatch(appSource, /id="advisor-engines-slot"[^>]*data-render-readonly/, "含表单控件的引擎卡片区不得标 data-render-readonly");
});
