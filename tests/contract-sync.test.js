"use strict";

/*
 * 前后端命令契约静态互检（T1 + TEST-01 注册闭环）。
 *
 * 数据来源（全部只读；analyzeContract 是纯函数，变异测试只在内存中改字符串）：
 * - src/*.js 里 `inv("...")` / `invFn("...")` / 注入的 `invoke("...")` 字面量；
 * - src-tauri/src/commands.rs 的 `dispatch` 分支（含 `|` 分组）与 `wrapper!` 列表；
 * - src-tauri/src/main.rs 的 `generate_handler!` 注册列表；
 * - src/web-adapter.js 的 demo `HANDLERS` / `UNSUPPORTED` 映射；
 * - tests/contract-allowlist.json 的显式例外；
 * - src/index.html 的脚本加载顺序。
 *
 * 双向闭环：frontend ⊆ dispatch，wrapper ⊆ dispatch，registered ⊆ dispatch ∪ desktop_only，
 * 且 frontend ⊆ registered、wrappers ⊆ registered。忘记注册不报错的旧缺口由内存变异锁定。
 * 只做集合比对，不执行页面、不访问网络、不写磁盘。
 */

const fs = require("node:fs");
const path = require("node:path");
const test = require("node:test");
const assert = require("node:assert/strict");

const root = path.join(__dirname, "..");
const read = (rel) => fs.readFileSync(path.join(root, rel), "utf8");
const uniqueSorted = (values) => [...new Set(values)].sort();

function loadContractSnapshot() {
  const dir = path.join(root, "src");
  const jsTexts = fs
    .readdirSync(dir)
    .filter((name) => name.endsWith(".js"))
    .map((name) => ({ name, text: fs.readFileSync(path.join(dir, name), "utf8") }));
  return {
    jsTexts,
    commandsText: read("src-tauri/src/commands.rs"),
    mainText: read("src-tauri/src/main.rs"),
    adapterText: read("src/web-adapter.js"),
    allowlist: JSON.parse(read("tests/contract-allowlist.json")),
  };
}

function extractFrontendCommands(jsTexts) {
  const names = [];
  for (const { name, text } of jsTexts) {
    for (const m of text.matchAll(/\b(?:inv|invFn|invoke)\(\s*"([a-z0-9_]+)"/g)) names.push(m[1]);
    assert.ok(
      !/\b(?:inv|invFn)\(\s*['`]/.test(text),
      `${name}: 命令名必须是双引号字面量（禁止单引号或模板字符串）`
    );
  }
  return uniqueSorted(names);
}

function extractDispatchCommandsRaw(commandsText) {
  const start = commandsText.indexOf("pub async fn dispatch");
  const end = commandsText.indexOf('other => Err(format!("未知命令', start);
  assert.ok(start >= 0, "commands.rs: 找不到 dispatch 函数");
  assert.ok(end > start, "commands.rs: dispatch 的兜底分支结构变化，需同步更新本测试");
  const names = [];
  // 把跨行的 `| "cmd"` 续行并回上一行，才能完整匹配分组分支（如 unsupported 的 17 条）。
  const body = commandsText.slice(start, end).replace(/\n\s*\|/g, " | ");
  for (const line of body.split(/\r?\n/)) {
    const arm = line.match(/^\s*((?:"[a-z0-9_]+"\s*\|\s*)*"[a-z0-9_]+")\s*=>/);
    if (!arm) continue;
    for (const m of arm[1].matchAll(/"([a-z0-9_]+)"/g)) names.push(m[1]);
  }
  return names;
}

function extractWrapperCommands(commandsText) {
  return uniqueSorted(
    [...commandsText.matchAll(/wrapper!\(\s*([a-z0-9_]+)/g)].map((m) => m[1])
  );
}

function extractRegisteredCommands(mainText) {
  const start = mainText.indexOf("tauri::generate_handler![");
  const end = mainText.indexOf("])", start);
  assert.ok(start >= 0 && end > start, "main.rs: generate_handler! 结构变化");
  return uniqueSorted(
    mainText
      .slice(start, end)
      .split(/[,\n]/)
      .map((token) => token.trim())
      .filter(Boolean)
      .map((token) => token.split("::").pop())
      .filter((token) => /^[a-z0-9_]+$/.test(token))
  );
}

function extractObjectKeys(source, constName) {
  const start = source.indexOf(`const ${constName} = {`);
  const end = source.indexOf("\n  };", start);
  assert.ok(start >= 0 && end > start, `web-adapter.js: 找不到 ${constName} 映射`);
  const body = source.slice(start, end);
  return uniqueSorted([...body.matchAll(/^\s{4}([a-z0-9_]+):/gm)].map((m) => m[1]));
}

const SCRIPT_ORDER = [
  "vendor/echarts.min.js",
  "holdings-model.js",
  "research-model.js",
  "view-guard.js",
  "ai-providers-model.js",
  "web-import-model.js",
  "web-fixtures.js",
  "web-adapter.js",
  "bridge.js",
  "layout-model.js",
  "app.js",
  "update-ui.js",
];

function extractScriptOrder() {
  return [...read("src/index.html").matchAll(/<script src="([^"]+)"><\/script>/g)].map((m) => m[1]);
}

/**
 * 纯契约分析：不读文件、不写文件、不访问网络。
 * 所有读取发生在 loadContractSnapshot；变异测试复制快照并在内存中替换文本。
 */
function analyzeContract({ jsTexts, commandsText, mainText, adapterText, allowlist }) {
  const frontend = extractFrontendCommands(jsTexts);
  const wrappers = extractWrapperCommands(commandsText);
  const dispatchRaw = extractDispatchCommandsRaw(commandsText);
  const dispatch = uniqueSorted(dispatchRaw);
  const registered = extractRegisteredCommands(mainText);
  const handlers = extractObjectKeys(adapterText, "HANDLERS");
  const unsupported = extractObjectKeys(adapterText, "UNSUPPORTED");

  const desktopOnly = new Set(allowlist.desktop_only || []);
  const frontendAllowed = new Set(allowlist.frontend_unregistered_allowed || []);
  const wrapperAllowed = new Set(allowlist.wrapper_unregistered_allowed || []);
  const demoAllowed = new Set(allowlist.demo_gaps_allowed || []);

  const seen = new Set();
  const duplicateSet = new Set();
  for (const cmd of dispatchRaw) {
    if (seen.has(cmd)) duplicateSet.add(cmd);
    seen.add(cmd);
  }

  return {
    frontend,
    wrappers,
    dispatchRaw,
    dispatch,
    registered,
    handlers,
    unsupported,
    duplicates: [...duplicateSet].sort(),
    errors: {
      frontendMissingDispatch: frontend.filter((cmd) => !dispatch.includes(cmd)),
      wrapperMissingDispatch: wrappers.filter((cmd) => !dispatch.includes(cmd)),
      registeredMissingDispatch: registered.filter(
        (cmd) => !dispatch.includes(cmd) && !desktopOnly.has(cmd)
      ),
      frontendMissingRegistered: frontend.filter(
        (cmd) => !registered.includes(cmd) && !frontendAllowed.has(cmd)
      ),
      wrapperMissingRegistered: wrappers.filter(
        (cmd) => !registered.includes(cmd) && !wrapperAllowed.has(cmd)
      ),
      demoGaps: frontend.filter(
        (cmd) =>
          !handlers.includes(cmd) && !unsupported.includes(cmd) && !demoAllowed.has(cmd)
      ),
      handlerUnsupportedOverlap: handlers.filter((cmd) => unsupported.includes(cmd)),
      demoUnknown: [...handlers, ...unsupported].filter(
        (cmd) => !dispatch.includes(cmd) && !desktopOnly.has(cmd)
      ),
    },
    stale: {
      desktop_only: [...desktopOnly].filter((cmd) => !registered.includes(cmd)),
      frontend_unregistered_allowed: [...frontendAllowed].filter(
        (cmd) => !frontend.includes(cmd) || registered.includes(cmd)
      ),
      wrapper_unregistered_allowed: [...wrapperAllowed].filter(
        (cmd) => !wrappers.includes(cmd) || registered.includes(cmd)
      ),
      demo_gaps_allowed: [...demoAllowed].filter((cmd) => !frontend.includes(cmd)),
    },
  };
}

const SNAPSHOT = loadContractSnapshot();
const analysis = analyzeContract(SNAPSHOT);

test("前端调用的命令都能在 dispatch 中找到实现", () => {
  assert.ok(analysis.frontend.length >= 50, `前端命令数量异常（可能扫描失效）：${analysis.frontend.length}`);
  assert.deepEqual(
    analysis.errors.frontendMissingDispatch,
    [],
    `前端调用但 dispatch 缺失：${analysis.errors.frontendMissingDispatch.join(", ")}`
  );
});

test("wrapper! 生成的 Tauri 命令都在 dispatch 中", () => {
  assert.ok(analysis.wrappers.length >= 30, `wrapper! 数量异常（可能扫描失效）：${analysis.wrappers.length}`);
  assert.deepEqual(
    analysis.errors.wrapperMissingDispatch,
    [],
    `wrapper! 存在但 dispatch 缺失：${analysis.errors.wrapperMissingDispatch.join(", ")}`
  );
});

test("generate_handler 注册的命令都在 dispatch 中（allowlist 只放桌面专有）", () => {
  assert.deepEqual(
    analysis.errors.registeredMissingDispatch,
    [],
    `Tauri 注册但 dispatch 缺失且未列入 allowlist：${analysis.errors.registeredMissingDispatch.join(", ")}`
  );
  assert.deepEqual(
    analysis.stale.desktop_only,
    [],
    `contract-allowlist.json 的 desktop_only 有过期条目：${analysis.stale.desktop_only.join(", ")}`
  );
});

test("新增注册闭环：前端与 wrapper 命令都必须在 generate_handler 注册", () => {
  assert.ok(analysis.frontend.length >= 50, `前端命令数量异常：${analysis.frontend.length}`);
  assert.ok(analysis.wrappers.length >= 30, `wrapper! 数量异常：${analysis.wrappers.length}`);
  assert.deepEqual(
    analysis.errors.frontendMissingRegistered,
    [],
    `前端调用但 Tauri 未注册：${analysis.errors.frontendMissingRegistered.join(", ")}`
  );
  assert.deepEqual(
    analysis.errors.wrapperMissingRegistered,
    [],
    `wrapper! 生成但 Tauri 未注册：${analysis.errors.wrapperMissingRegistered.join(", ")}`
  );
  assert.deepEqual(analysis.stale.frontend_unregistered_allowed, []);
  assert.deepEqual(analysis.stale.wrapper_unregistered_allowed, []);
});

test("前端命令都有 demo 处理器或显式 unsupported", () => {
  assert.deepEqual(
    analysis.errors.demoGaps,
    [],
    `前端调用但 demo 既无处理器也未声明 unsupported：${analysis.errors.demoGaps.join(", ")}`
  );
  assert.deepEqual(
    analysis.stale.demo_gaps_allowed,
    [],
    `contract-allowlist.json 的 demo_gaps_allowed 有过期条目：${analysis.stale.demo_gaps_allowed.join(", ")}`
  );
});

test("demo 的 HANDLERS 与 UNSUPPORTED 不重叠，且都是真实命令", () => {
  assert.deepEqual(
    analysis.errors.handlerUnsupportedOverlap,
    [],
    `同一命令同时出现在 HANDLERS 与 UNSUPPORTED：${analysis.errors.handlerUnsupportedOverlap.join(", ")}`
  );
  assert.deepEqual(
    analysis.errors.demoUnknown,
    [],
    `demo 引用了不存在的命令：${analysis.errors.demoUnknown.join(", ")}`
  );
});

test("dispatch 没有重复的命令分支", () => {
  assert.deepEqual(
    analysis.duplicates,
    [],
    `dispatch 存在重复分支：${analysis.duplicates.join(", ")}`
  );
});

test("index.html 的脚本加载顺序固定", () => {
  assert.deepEqual(extractScriptOrder(), SCRIPT_ORDER);
});

test("未注册命令的 allowlist 不能掩盖已经注册的命令", () => {
  const overAllowed = analyzeContract({
    ...SNAPSHOT,
    allowlist: {
      ...SNAPSHOT.allowlist,
      frontend_unregistered_allowed: ["get_etf_metrics"],
      wrapper_unregistered_allowed: ["get_etf_metrics"],
    },
  });
  assert.deepEqual(
    overAllowed.stale.frontend_unregistered_allowed,
    ["get_etf_metrics"],
    "已注册却仍列入 frontend_unregistered_allowed 的条目必须报过期"
  );
  assert.deepEqual(
    overAllowed.stale.wrapper_unregistered_allowed,
    ["get_etf_metrics"],
    "已注册却仍列入 wrapper_unregistered_allowed 的条目必须报过期"
  );
});

test("registration closure rejects a removed generate_handler entry in memory", () => {
  const removed = SNAPSHOT.mainText.replace(/^\s*commands::get_etf_metrics,\s*$/m, "");
  assert.notEqual(removed, SNAPSHOT.mainText, "mutation fixture must remove the real registration line");
  const result = analyzeContract({ ...SNAPSHOT, mainText: removed });
  assert.ok(result.errors.frontendMissingRegistered.includes("get_etf_metrics"));
  assert.ok(result.errors.wrapperMissingRegistered.includes("get_etf_metrics"));
  const allowed = analyzeContract({
    ...SNAPSHOT,
    mainText: removed,
    allowlist: {
      ...SNAPSHOT.allowlist,
      frontend_unregistered_allowed: ["get_etf_metrics"],
      wrapper_unregistered_allowed: ["get_etf_metrics"],
    },
  });
  assert.deepEqual(allowed.errors.frontendMissingRegistered, []);
  assert.deepEqual(allowed.errors.wrapperMissingRegistered, []);
  assert.deepEqual(allowed.stale.frontend_unregistered_allowed, []);
  assert.deepEqual(allowed.stale.wrapper_unregistered_allowed, []);
});

test("a fake frontend invocation is caught in memory without touching the repository", () => {
  const fakeJs = SNAPSHOT.jsTexts.map((file, index) =>
    index === 0 ? { ...file, text: `${file.text}\ninv("contract_fake_command");\n` } : file
  );
  const result = analyzeContract({ ...SNAPSHOT, jsTexts: fakeJs });
  assert.ok(result.frontend.includes("contract_fake_command"));
  assert.ok(result.errors.frontendMissingDispatch.includes("contract_fake_command"));
  assert.ok(result.errors.frontendMissingRegistered.includes("contract_fake_command"));
});
