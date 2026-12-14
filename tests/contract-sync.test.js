"use strict";

/*
 * 前后端命令契约静态互检（T1）。
 *
 * 数据来源（全部只读）：
 * - src/*.js 里 `inv("...")` / `invFn("...")` / 注入的 `invoke("...")` 字面量；
 * - src-tauri/src/commands.rs 的 `dispatch` 分支（含 `|` 分组）与 `wrapper!` 列表；
 * - src-tauri/src/main.rs 的 `generate_handler!` 注册列表；
 * - src/web-adapter.js 的 demo `HANDLERS` / `UNSUPPORTED` 映射；
 * - src/index.html 的脚本加载顺序。
 *
 * 只做集合比对，不执行页面、不访问网络。任何一端漏接或拼错，这里必须变红。
 */

const fs = require("node:fs");
const path = require("node:path");
const test = require("node:test");
const assert = require("node:assert/strict");

const root = path.join(__dirname, "..");
const read = (rel) => fs.readFileSync(path.join(root, rel), "utf8");
const uniqueSorted = (values) => [...new Set(values)].sort();
const allowlist = JSON.parse(read("tests/contract-allowlist.json"));

function extractFrontendCommands() {
  const dir = path.join(root, "src");
  const files = fs.readdirSync(dir).filter((name) => name.endsWith(".js"));
  const names = [];
  for (const file of files) {
    const text = fs.readFileSync(path.join(dir, file), "utf8");
    for (const m of text.matchAll(/\b(?:inv|invFn|invoke)\(\s*"([a-z0-9_]+)"/g)) names.push(m[1]);
    assert.ok(
      !/\b(?:inv|invFn)\(\s*['`]/.test(text),
      `${file}: 命令名必须是双引号字面量（禁止单引号或模板字符串）`
    );
  }
  return uniqueSorted(names);
}

function extractDispatchCommandsRaw() {
  const text = read("src-tauri/src/commands.rs");
  const start = text.indexOf("pub async fn dispatch");
  const end = text.indexOf('other => Err(format!("未知命令', start);
  assert.ok(start >= 0, "commands.rs: 找不到 dispatch 函数");
  assert.ok(end > start, "commands.rs: dispatch 的兜底分支结构变化，需同步更新本测试");
  const names = [];
  // 把跨行的 `| "cmd"` 续行并回上一行，才能完整匹配分组分支（如 unsupported 的 17 条）。
  const body = text.slice(start, end).replace(/\n\s*\|/g, " | ");
  for (const line of body.split(/\r?\n/)) {
    const arm = line.match(/^\s*((?:"[a-z0-9_]+"\s*\|\s*)*"[a-z0-9_]+")\s*=>/);
    if (!arm) continue;
    for (const m of arm[1].matchAll(/"([a-z0-9_]+)"/g)) names.push(m[1]);
  }
  return names;
}

function extractWrapperCommands() {
  return uniqueSorted(
    [...read("src-tauri/src/commands.rs").matchAll(/wrapper!\(\s*([a-z0-9_]+)/g)].map((m) => m[1])
  );
}

function extractRegisteredCommands() {
  const text = read("src-tauri/src/main.rs");
  const start = text.indexOf("tauri::generate_handler![");
  const end = text.indexOf("])", start);
  assert.ok(start >= 0 && end > start, "main.rs: generate_handler! 结构变化");
  return uniqueSorted(
    text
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

test("前端调用的命令都能在 dispatch 中找到实现", () => {
  const frontend = extractFrontendCommands();
  const dispatch = uniqueSorted(extractDispatchCommandsRaw());
  assert.ok(frontend.length >= 50, `前端命令数量异常（可能扫描失效）：${frontend.length}`);
  const missing = frontend.filter((cmd) => !dispatch.includes(cmd));
  assert.deepEqual(missing, [], `前端调用但 dispatch 缺失：${missing.join(", ")}`);
});

test("wrapper! 生成的 Tauri 命令都在 dispatch 中", () => {
  const wrappers = extractWrapperCommands();
  const dispatch = uniqueSorted(extractDispatchCommandsRaw());
  assert.ok(wrappers.length >= 30, `wrapper! 数量异常（可能扫描失效）：${wrappers.length}`);
  const missing = wrappers.filter((cmd) => !dispatch.includes(cmd));
  assert.deepEqual(missing, [], `wrapper! 存在但 dispatch 缺失：${missing.join(", ")}`);
});

test("generate_handler 注册的命令都在 dispatch 中（allowlist 只放桌面专有）", () => {
  const registered = extractRegisteredCommands();
  const dispatch = uniqueSorted(extractDispatchCommandsRaw());
  const allowed = new Set(allowlist.desktop_only || []);
  const missing = registered.filter((cmd) => !dispatch.includes(cmd) && !allowed.has(cmd));
  assert.deepEqual(missing, [], `Tauri 注册但 dispatch 缺失且未列入 allowlist：${missing.join(", ")}`);
  const stale = [...allowed].filter((cmd) => !registered.includes(cmd));
  assert.deepEqual(stale, [], `contract-allowlist.json 的 desktop_only 有过期条目：${stale.join(", ")}`);
});

test("前端命令都有 demo 处理器或显式 unsupported", () => {
  const frontend = extractFrontendCommands();
  const adapter = read("src/web-adapter.js");
  const handlers = extractObjectKeys(adapter, "HANDLERS");
  const unsupported = extractObjectKeys(adapter, "UNSUPPORTED");
  const allowed = new Set(allowlist.demo_gaps_allowed || []);
  const gaps = frontend.filter(
    (cmd) => !handlers.includes(cmd) && !unsupported.includes(cmd) && !allowed.has(cmd)
  );
  assert.deepEqual(
    gaps,
    [],
    `前端调用但 demo 既无处理器也未声明 unsupported：${gaps.join(", ")}`
  );
  const stale = [...allowed].filter((cmd) => !frontend.includes(cmd));
  assert.deepEqual(stale, [], `contract-allowlist.json 的 demo_gaps_allowed 有过期条目：${stale.join(", ")}`);
});

test("demo 的 HANDLERS 与 UNSUPPORTED 不重叠，且都是真实命令", () => {
  const adapter = read("src/web-adapter.js");
  const handlers = extractObjectKeys(adapter, "HANDLERS");
  const unsupported = extractObjectKeys(adapter, "UNSUPPORTED");
  const overlap = handlers.filter((cmd) => unsupported.includes(cmd));
  assert.deepEqual(overlap, [], `同一命令同时出现在 HANDLERS 与 UNSUPPORTED：${overlap.join(", ")}`);

  const dispatch = uniqueSorted(extractDispatchCommandsRaw());
  const desktopOnly = allowlist.desktop_only || [];
  const unknown = [...handlers, ...unsupported].filter(
    (cmd) => !dispatch.includes(cmd) && !desktopOnly.includes(cmd)
  );
  assert.deepEqual(unknown, [], `demo 引用了不存在的命令：${unknown.join(", ")}`);
});

test("dispatch 没有重复的命令分支", () => {
  const raw = extractDispatchCommandsRaw();
  const seen = new Set();
  const duplicates = new Set();
  for (const cmd of raw) {
    if (seen.has(cmd)) duplicates.add(cmd);
    seen.add(cmd);
  }
  assert.deepEqual([...duplicates].sort(), [], `dispatch 存在重复分支：${[...duplicates].join(", ")}`);
});

test("index.html 的脚本加载顺序固定", () => {
  assert.deepEqual(extractScriptOrder(), SCRIPT_ORDER);
});
