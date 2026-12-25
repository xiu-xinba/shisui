"use strict";

const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");

const SOURCE = fs.readFileSync(path.join(__dirname, "..", "src", "serve-presence.js"), "utf8");
const flush = () => new Promise((resolve) => setImmediate(resolve));

function makeHarness(options = {}) {
  const presence = options.presence !== false;
  const token = options.token || "test-token";
  const listeners = {};
  const fetches = [];
  const timers = new Map();
  let nextTimer = 1;

  class FakeAbortController {
    constructor() {
      this.signal = { aborted: false };
    }
    abort() {
      this.signal.aborted = true;
    }
  }

  function fetch(url, init) {
    const record = { url, init, resolveRead: null, done: false };
    fetches.push(record);
    return Promise.resolve({
      ok: true,
      body: {
        getReader() {
          return {
            read() {
              return new Promise((resolve) => {
                record.resolveRead = resolve;
              });
            },
          };
        },
      },
    });
  }

  function setTimeoutStub(fn, ms) {
    const id = nextTimer++;
    timers.set(id, { fn, ms, cleared: false });
    return id;
  }
  function clearTimeoutStub(id) {
    const timer = timers.get(id);
    if (timer) timer.cleared = true;
  }

  const context = vm.createContext({
    document: {
      querySelector(selector) {
        if (selector.includes("presence")) return presence ? {} : null;
        if (selector.includes("token")) return { getAttribute: () => token };
        return null;
      },
    },
    window: {
      addEventListener(type, fn) {
        listeners[type] = fn;
      },
    },
    fetch,
    AbortController: FakeAbortController,
    setTimeout: setTimeoutStub,
    clearTimeout: clearTimeoutStub,
  });
  vm.runInContext(SOURCE, context, { filename: "src/serve-presence.js" });
  return {
    listeners,
    fetches,
    timers,
    activeTimers: () => [...timers.values()].filter((t) => !t.cleared),
  };
}

test("presence script is inert without the serve-web meta marker", async () => {
  const h = makeHarness({ presence: false });
  await flush();
  assert.equal(h.fetches.length, 0);
  assert.equal(h.listeners.pagehide, undefined);
});

test("serve-web presence opens an authenticated stream without putting token in URL", async () => {
  const h = makeHarness();
  await flush();
  assert.equal(h.fetches.length, 1);
  const first = h.fetches[0];
  assert.equal(first.url, "/api/serve-presence");
  assert.ok(!first.url.includes("token"));
  assert.equal(first.init.method, "GET");
  assert.equal(first.init.cache, "no-store");
  assert.equal(first.init.credentials, "omit");
  assert.equal(first.init.headers["x-shisui-token"], "test-token");
  assert.equal(typeof first.resolveRead, "function");
});

test("pagehide aborts the stream and never schedules a reconnect", async () => {
  const h = makeHarness();
  await flush();
  const first = h.fetches[0];
  h.listeners.pagehide({ persisted: false });
  assert.equal(first.init.signal.aborted, true);
  first.resolveRead({ done: true });
  await flush();
  assert.equal(h.fetches.length, 1);
  assert.equal(h.activeTimers().length, 0);
});

test("an unexpectedly closed stream while the page lives retries after 500ms", async () => {
  const h = makeHarness();
  await flush();
  h.fetches[0].resolveRead({ done: true });
  await flush();
  const active = h.activeTimers();
  assert.equal(active.length, 1);
  assert.equal(active[0].ms, 500);
  active[0].fn();
  await flush();
  assert.equal(h.fetches.length, 2);
});

test("bfcache pageshow reconnects and a stale stream cannot schedule another retry", async () => {
  const h = makeHarness();
  await flush();
  const first = h.fetches[0];
  h.listeners.pagehide({ persisted: true });
  assert.equal(first.init.signal.aborted, true);
  h.listeners.pageshow({ persisted: true });
  await flush();
  assert.equal(h.fetches.length, 2);
  assert.equal(h.fetches[1].init.signal.aborted, false);
  first.resolveRead({ done: true });
  await flush();
  assert.equal(h.activeTimers().length, 0, "stale aborted connection must not schedule another connection");
  assert.equal(h.fetches.length, 2);
});

test("presence implementation does not depend on throttled setInterval timers", () => {
  assert.ok(!SOURCE.includes("setInterval"));
});

test("serve-presence captures token value once and ignores later token meta mutation", async () => {
  let tokenValue = "initial-token-123";
  const fetches = [];
  const timers = new Map();
  let nextTimer = 1;
  class FakeAbortController {
    constructor() { this.signal = { aborted: false }; }
    abort() { this.signal.aborted = true; }
  }
  const context = vm.createContext({
    document: {
      querySelector(selector) {
        if (selector.includes("presence")) return {};
        if (selector.includes("token")) return { getAttribute: () => tokenValue };
        return null;
      },
    },
    window: { addEventListener() {} },
    fetch(url, init) {
      const rec = { url, init, resolveRead: null };
      fetches.push(rec);
      return Promise.resolve({
        ok: true,
        body: { getReader: () => ({ read: () => new Promise((r) => { rec.resolveRead = r; }) }) },
      });
    },
    AbortController: FakeAbortController,
    setTimeout(fn, ms) { const id = nextTimer++; timers.set(id, { fn, ms }); return id; },
    clearTimeout(id) { timers.delete(id); },
  });
  vm.runInContext(SOURCE, context, { filename: "src/serve-presence.js" });
  await flush();
  assert.equal(fetches.length, 1);
  assert.equal(fetches[0].init.headers["x-shisui-token"], "initial-token-123");

  // 模拟 bridge.js 移除或清空 meta 属性后触发断流重连，仍应使用首次捕获的 token。
  tokenValue = "";
  fetches[0].resolveRead({ done: true });
  await flush();
  assert.equal(timers.size, 1);
  [...timers.values()][0].fn();
  await flush();
  assert.equal(fetches.length, 2);
  assert.equal(fetches[1].init.headers["x-shisui-token"], "initial-token-123");
});

test("Web Locks coordinates multiple tabs onto a single SSE stream and hands off on leader close", async () => {
  // 模拟浏览器同源 navigator.locks（含 ifAvailable 探测与排队接管）：同一时刻仅 1 个标签持锁。
  let held = false;
  const queue = [];
  function pump() {
    if (held) return;
    while (queue.length > 0) {
      const next = queue.shift();
      if (next.signal && next.signal.aborted) continue;
      held = true;
      Promise.resolve()
        .then(() => next.cb({ name: next.name }))
        .then(
          (val) => { held = false; next.resolve(val); pump(); },
          (err) => { held = false; next.reject(err); pump(); }
        );
      return;
    }
  }
  const sharedLocks = {
    request(name, opts, cb) {
      return new Promise((resolve, reject) => {
        if (opts && opts.ifAvailable) {
          if (held) {
            Promise.resolve().then(() => cb(null)).then(resolve, reject);
            return;
          }
          held = true;
          Promise.resolve()
            .then(() => cb({ name }))
            .then(
              (val) => { held = false; resolve(val); pump(); },
              (err) => { held = false; reject(err); pump(); }
            );
          return;
        }
        const entry = { name, signal: opts && opts.signal, cb, resolve, reject };
        if (entry.signal) {
          entry.signal.onAbort = () => {
            const idx = queue.indexOf(entry);
            if (idx >= 0) queue.splice(idx, 1);
            const e = new Error("aborted");
            e.name = "AbortError";
            reject(e);
          };
        }
        queue.push(entry);
        pump();
      });
    },
  };

  function spawnTab() {
    const listeners = {};
    const fetches = [];
    class FakeAbortController {
      constructor() { this.signal = { aborted: false, onAbort: null }; }
      abort() {
        this.signal.aborted = true;
        if (typeof this.signal.onAbort === "function") this.signal.onAbort();
      }
    }
    const ctx = vm.createContext({
      navigator: { locks: sharedLocks },
      document: {
        querySelector(selector) {
          if (selector.includes("presence")) return {};
          if (selector.includes("token")) return { getAttribute: () => "tok-multi" };
          return null;
        },
      },
      window: { addEventListener(type, fn) { listeners[type] = fn; } },
      fetch(url, init) {
        const rec = { url, init, resolveRead: null };
        fetches.push(rec);
        return Promise.resolve({
          ok: true,
          body: { getReader: () => ({ read: () => new Promise((r) => { rec.resolveRead = r; }) }) },
        });
      },
      AbortController: FakeAbortController,
      setTimeout() { return 1; },
      clearTimeout() {},
    });
    vm.runInContext(SOURCE, ctx, { filename: "src/serve-presence.js" });
    return {
      listeners,
      fetches,
      activeStreams: () => fetches.filter((f) => !f.init.signal.aborted).length,
    };
  }

  // 打开 6 个标签页：稳态仅 leader 保持 1 条活跃 SSE，其余 5 个标签探测让位后 0 条活跃 SSE。
  const tabs = Array.from({ length: 6 }, () => spawnTab());
  await flush();
  await flush();
  assert.equal(tabs[0].activeStreams(), 1, "leader 应保持 1 条活跃 SSE");
  for (let i = 1; i < tabs.length; i += 1) {
    assert.equal(tabs[i].activeStreams(), 0, `非 leader 标签 #${i} 稳态不应占用 SSE 连接槽`);
  }

  // 关闭一个排队中的 follower，不应打开新 SSE。
  const tab1CountBefore = tabs[1].fetches.length;
  tabs[1].listeners.pagehide({ persisted: false });
  await flush();
  assert.equal(tabs[1].fetches.length, tab1CountBefore);
  assert.equal(tabs[1].activeStreams(), 0);

  // 关闭 leader，下一个存活的 follower（tab #2）立即接管并保持 1 条活跃 SSE。
  tabs[0].listeners.pagehide({ persisted: false });
  await flush();
  await flush();
  assert.equal(tabs[0].activeStreams(), 0);
  assert.equal(tabs[2].activeStreams(), 1, "leader 关闭后下一个存活标签必须立即接管 SSE");
  assert.equal(tabs[3].activeStreams(), 0);
});
