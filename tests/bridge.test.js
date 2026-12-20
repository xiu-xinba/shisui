"use strict";

const test = require("node:test");
const assert = require("node:assert/strict");
const {
  makeDemoAdapter,
  makeDocument,
  makeLocalStorage,
  resetAdapterCache,
} = require("./web-adapter-sandbox.js");

function loadBridgeOnly({ serveToken = null, tauriInvoke = null, fetchImpl = null, adapter = null } = {}) {
  resetAdapterCache();
  const doc = makeDocument({ serveToken });
  const win = {
    document: doc,
    localStorage: makeLocalStorage(),
    setTimeout,
    clearTimeout,
    addEventListener: () => {},
    removeEventListener: () => {},
  };
  if (tauriInvoke) win.__TAURI__ = { core: { invoke: tauriInvoke } };
  if (adapter) win.ShisuiWebAdapter = adapter;
  globalThis.window = win;
  globalThis.document = doc;
  globalThis.fetch = fetchImpl || (() => Promise.reject(new Error("unexpected fetch")));
  const metaBefore = doc.querySelector('meta[name="shisui-serve-token"]');
  require("../src/bridge.js");
  return { bridge: win.ShisuiBridge, doc, win, metaBefore };
}

function makeFakeHoldingsFile(name = "holdings.tsv", content = "证券代码\t证券名称\t股票余额\t成本价\n510300\t沪深300ETF\t1000\t3.900") {
  const bytes = Buffer.from(content, "utf8");
  const ab = bytes.buffer.slice(bytes.byteOffset, bytes.byteOffset + bytes.byteLength);
  return {
    name,
    size: bytes.byteLength,
    lastModified: Date.UTC(2026, 10, 18, 8, 0, 0),
    arrayBuffer: async () => ab,
  };
}

test("bridge reads shisui-serve-token meta, removes it from DOM immediately, and sends X-Shisui-Token", async () => {
  const calls = [];
  const { bridge, doc, metaBefore } = loadBridgeOnly({
    serveToken: "serve-secret-token-xyz",
    fetchImpl: async (url, init) => {
      calls.push({ url, init });
      return {
        ok: true,
        status: 200,
        json: async () => ({ ok: true, data: [{ code: "510300" }] }),
      };
    },
  });

  assert.equal(bridge.runtime, "serve");
  assert.equal(bridge.isServe, true);
  assert.equal(bridge.isWeb, true);
  assert.equal(bridge.isDemo, false);
  assert.ok(metaBefore, "加载 bridge 前页面存在 token meta");
  assert.equal(metaBefore.removed, true, "读取后必须调用 meta.remove() 清除 DOM 节点");
  assert.equal(doc.querySelector('meta[name="shisui-serve-token"]'), null, "DOM 中不得再查询到 token meta");

  const data = await bridge.invoke("load_holdings");
  assert.deepEqual(data, [{ code: "510300" }]);
  assert.equal(calls.length, 1);
  assert.equal(calls[0].url, "/api/invoke");
  assert.equal(calls[0].init.method, "POST");
  assert.equal(calls[0].init.headers["X-Shisui-Token"], "serve-secret-token-xyz");
  assert.deepEqual(JSON.parse(calls[0].init.body), { cmd: "load_holdings", args: {} });
});

test("bridge maps HTTP 401/403/413/415 and transport/protocol errors cleanly", async () => {
  const cases = [
    [401, "Unauthorized", "本地服务令牌无效或已过期，请刷新页面（重启 --serve 后必须刷新）"],
    [403, "Forbidden", "本地服务拒绝了请求来源"],
    [413, "Payload Too Large", "请求体过大"],
    [415, "Unsupported Media Type", "请求格式不被本地服务接受"],
    [502, "Bad Gateway", "本地服务请求失败（HTTP 502 Bad Gateway）"],
  ];

  for (const [status, statusText, expectedMsg] of cases) {
    const { bridge } = loadBridgeOnly({
      serveToken: "tok",
      fetchImpl: async () => ({ ok: false, status, statusText }),
    });
    await assert.rejects(
      () => bridge.invoke("load_holdings"),
      (err) => err === expectedMsg,
      `HTTP ${status} 错误映射不匹配: ${expectedMsg}`
    );
  }

  const { bridge: netErrBridge } = loadBridgeOnly({
    serveToken: "tok",
    fetchImpl: async () => { throw new Error("ECONNREFUSED"); },
  });
  await assert.rejects(
    () => netErrBridge.invoke("load_holdings"),
    (err) => err === "本地服务连接中断，请确认 --serve 仍在运行"
  );

  const { bridge: badJsonBridge } = loadBridgeOnly({
    serveToken: "tok",
    fetchImpl: async () => ({ ok: true, status: 200, json: async () => ({ nope: true }) }),
  });
  await assert.rejects(
    () => badJsonBridge.invoke("load_holdings"),
    (err) => err === "本地服务返回格式异常"
  );

  const { bridge: bizErrBridge } = loadBridgeOnly({
    serveToken: "tok",
    fetchImpl: async () => ({ ok: true, status: 200, json: async () => ({ ok: false, error: "持仓校验失败" }) }),
  });
  await assert.rejects(
    () => bizErrBridge.invoke("load_holdings"),
    (err) => err === "持仓校验失败"
  );
});

test("bridge serve mode routes only local commands to web-adapter and blocks resetDemoData", async () => {
  const fetchCalls = [];
  const adapterCalls = [];
  const { bridge } = loadBridgeOnly({
    serveToken: "tok",
    fetchImpl: async (url, init) => {
      fetchCalls.push(JSON.parse(init.body).cmd);
      return { ok: true, status: 200, json: async () => ({ ok: true, data: "from-serve" }) };
    },
    adapter: {
      invoke: (cmd, args) => {
        adapterCalls.push({ cmd, args });
        return "from-local-adapter";
      },
      resetDemoData: () => { throw new Error("should not run"); },
    },
  });

  for (const localCmd of ["pick_holdings_file", "parse_holdings_file", "is_fullscreen", "toggle_fullscreen", "exit_fullscreen"]) {
    const out = await bridge.invoke(localCmd, { x: 1 });
    assert.equal(out, "from-local-adapter");
  }
  assert.equal(fetchCalls.length, 0);
  assert.equal(adapterCalls.length, 5);

  const nonLocalOut = await bridge.invoke("get_app_status");
  assert.equal(nonLocalOut, "from-serve");
  assert.deepEqual(fetchCalls, ["get_app_status"]);

  await assert.rejects(
    () => bridge.resetDemoData(),
    (err) => err === "本地服务模式不提供演示数据重置"
  );
});

test("web-adapter serveLocalOnly rejects non-local commands and resetDemoData", async () => {
  const sandbox = makeDemoAdapter({
    serveToken: "tok-serve",
    loadBridge: true,
    fetchImpl: async () => ({ ok: true, status: 200, json: async () => ({ ok: true, data: null }) }),
  });

  assert.equal(sandbox.document.querySelector('meta[name="shisui-serve-token"]'), null, "bridge 加载后 token meta 已移除");
  assert.equal(await sandbox.invoke("is_fullscreen"), false, "本地命令仍允许");

  for (const blockedCmd of ["load_holdings", "save_holdings", "get_app_status", "fetch_market", "list_ai_providers"]) {
    await assert.rejects(
      () => sandbox.invoke(blockedCmd),
      (err) => err === "本地服务模式下该命令必须通过 /api/invoke 执行",
      `serveLocalOnly 必须拒绝 ${blockedCmd}`
    );
  }

  assert.throws(
    () => sandbox.adapter.resetDemoData(),
    (err) => err === "本地服务模式不提供演示数据重置"
  );
});

test("web-adapter isPrivateHost rejects IPv4-mapped IPv6 and embedded private IPv4 URLs", async () => {
  const demo = makeDemoAdapter();
  const blockedUrls = [
    "http://[::ffff:7f00:1]/v1",
    "http://[::ffff:127.0.0.1]/v1",
    "http://[::ffff:10.0.0.1]/v1",
    "http://[::ffff:192.168.1.1]/v1",
    "http://[::ffff:169.254.169.254]/v1",
    "http://[::ffff:0.0.0.0]/v1",
    "http://[0:0:0:0:0:ffff:127.0.0.1]/v1",
    "http://[::7f00:1]/v1",
    "http://[64:ff9b::7f00:1]/v1",
  ];

  for (const url of blockedUrls) {
    await assert.rejects(
      () => demo.invoke("save_ai_provider", {
        provider: { name: "bad", base_url: url, model: "m1" },
      }),
      (err) => String(err).includes("本机或内网"),
      `应拒绝内网/环回映射地址: ${url}`
    );
  }

  for (const publicUrl of [
    "https://[::ffff:8.8.8.8]/v1",
    "https://[::ffff:808:808]/v1",
    "https://[64:ff9b::808:808]/v1",
  ]) {
    const view = await demo.invoke("save_ai_provider", {
      provider: { name: "pub", base_url: publicUrl, model: "m1" },
    });
    assert.ok(view.providers.some((p) => p.base_url === publicUrl), `公网映射地址应被允许: ${publicUrl}`);
  }
});

test("web-adapter and web-fixtures expose 1.5.3-web runtime version", async () => {
  const demo = makeDemoAdapter();
  const upd = await demo.invoke("check_update");
  assert.equal(upd.current, "1.5.3-web");
  const status = await demo.invoke("get_app_status");
  assert.equal(status.version, "1.5.3-web");
});

test("web-adapter supports both camelCase and snake_case params for get_etf_metrics and save_holdings_checked", async () => {
  const demo = makeDemoAdapter();
  const byCamel = await demo.invoke("get_etf_metrics", { fundCode: "510300" });
  const bySnake = await demo.invoke("get_etf_metrics", { fund_code: "510300" });
  assert.equal(byCamel.binding.fund_code, "510300");
  assert.equal(bySnake.binding.fund_code, "510300");
  assert.equal(bySnake.binding.index_code, byCamel.binding.index_code);

  const state0 = await demo.invoke("load_holdings_state");
  const res1 = await demo.invoke("save_holdings_checked", {
    holdings: [{ code: "510300", name: "沪深300ETF", cost: 3.9, shares: 1000 }],
    expectedRevision: state0.revision,
  });
  assert.ok(typeof res1.revision === "string" && res1.revision !== state0.revision);

  const res2 = await demo.invoke("save_holdings_checked", {
    holdings: [{ code: "510500", name: "中证500ETF", cost: 5.5, shares: 500 }],
    expected_revision: res1.revision,
  });
  assert.ok(typeof res2.revision === "string" && res2.revision !== res1.revision);
});

test("web-adapter cleans up consumed and stale fileTokens entries", async () => {
  const demo = makeDemoAdapter();
  demo.queueFile(makeFakeHoldingsFile("a.tsv"));
  const token = await demo.invoke("pick_holdings_file");
  const parsed = await demo.invoke("parse_holdings_file", { path: token });
  assert.equal(parsed.rows.length, 1);
  assert.equal(parsed.rows[0].code, "510300");

  await assert.rejects(
    () => demo.invoke("parse_holdings_file", { path: token }),
    (err) => err === "请重新选择持仓文件（文件会话已失效）",
    "已消费的 fileToken 应清理释放"
  );

  // 连续选择超过上限的未消费文件时，最早的过期 token 应被淘汰。
  const tokens = [];
  for (let i = 0; i < 12; i++) {
    demo.queueFile(makeFakeHoldingsFile(`f${i}.tsv`));
    tokens.push(await demo.invoke("pick_holdings_file"));
  }
  await assert.rejects(
    () => demo.invoke("parse_holdings_file", { path: tokens[0] }),
    (err) => err === "请重新选择持仓文件（文件会话已失效）",
    "超限未消费的旧 fileToken 应被淘汰"
  );
  const latestParsed = await demo.invoke("parse_holdings_file", { path: tokens[tokens.length - 1] });
  assert.equal(latestParsed.source, "f11.tsv");
});
