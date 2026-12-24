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
