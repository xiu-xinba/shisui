"use strict";

const test = require("node:test");
const assert = require("node:assert/strict");

function deferred() {
  let resolve;
  let reject;
  const promise = new Promise((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

async function flushMicrotasks(rounds = 8) {
  for (let i = 0; i < rounds; i++) {
    await Promise.resolve();
  }
}

function makeFakeElement(id = "") {
  const listeners = new Map();
  const attrs = new Map();
  const classes = new Set();
  const el = {
    id,
    _html: "",
    textContent: "",
    hidden: false,
    style: {},
    className: "",
    attributes: attrs,
    classList: {
      add(...xs) { xs.forEach((x) => classes.add(x)); },
      remove(...xs) { xs.forEach((x) => classes.delete(x)); },
      toggle(x, force) {
        if (force === undefined) {
          if (classes.has(x)) classes.delete(x);
          else classes.add(x);
        } else if (force) classes.add(x);
        else classes.delete(x);
      },
      contains(x) { return classes.has(x); },
    },
    setAttribute(k, v) { attrs.set(k, String(v)); },
    getAttribute(k) { return attrs.get(k) ?? null; },
    removeAttribute(k) { attrs.delete(k); },
    addEventListener(type, fn) {
      if (!listeners.has(type)) listeners.set(type, []);
      listeners.get(type).push(fn);
    },
    click() {
      for (const fn of listeners.get("click") || []) fn({ preventDefault() {} });
    },
  };
  return el;
}

function createUpdateHarness({ invokeImpl, confirmImpl } = {}) {
  const dynamicEls = new Map();
  const bodyEl = makeFakeElement("update-sheet-body");
  let bodyHtml = "";
  Object.defineProperty(bodyEl, "innerHTML", {
    get() { return bodyHtml; },
    set(val) {
      bodyHtml = String(val ?? "");
      dynamicEls.clear();
      const idMatches = bodyHtml.matchAll(/\bid="([^"]+)"/g);
      for (const m of idMatches) {
        dynamicEls.set("#" + m[1], makeFakeElement(m[1]));
      }
      if (bodyHtml.includes('class="update-bar')) {
        dynamicEls.set(".update-bar", makeFakeElement(""));
      }
    },
  });

  const doc = {
    body: makeFakeElement("body"),
    querySelector(sel) {
      if (sel === "#update-sheet-body") return bodyEl;
      return dynamicEls.get(sel) || null;
    },
  };

  let sheetToken = 1;
  const state = {
    updateInfo: {
      available: true,
      current: "1.4.0.9",
      latest: "1.4.0.10",
      file: "Shisui-Setup-1.4.0.10.exe",
      size: 1024,
      notes: "Bug fixes",
    },
    updateChecking: false,
    updateInstalling: false,
    updateError: null,
    updatePhase: "idle",
    updatePercent: 0,
    updateMessage: "",
    updatePrepared: null,
  };

  let now = 0;
  let nextTimerId = 1;
  const timers = [];
  const fakeSetTimeout = (fn, ms = 0) => {
    const id = nextTimerId++;
    timers.push({ id, at: now + ms, fn, cancelled: false });
    return id;
  };
  const fakeClearTimeout = (id) => {
    const t = timers.find((x) => x.id === id);
    if (t) t.cancelled = true;
  };
  const advanceTimers = async (ms) => {
    const target = now + ms;
    while (true) {
      const next = timers
        .filter((t) => !t.cancelled && t.at <= target)
        .sort((a, b) => a.at - b.at)[0];
      if (!next) break;
      next.cancelled = true;
      now = next.at;
      next.fn();
      await flushMicrotasks();
    }
    now = target;
  };

  global.window = { ShisuiUpdateUI: undefined };
  global.document = doc;
  delete require.cache[require.resolve("../src/update-ui.js")];
  const UU = require("../src/update-ui.js");
  assert.equal(typeof UU.createUpdateController, "function", "update-ui.js 必须导出 createUpdateController");

  let badgeSyncs = 0;
  let aboutSyncs = 0;
  let closeRequests = 0;
  const controller = UU.createUpdateController({
    state,
    document: doc,
    getSheetToken: () => sheetToken,
    inv: invokeImpl || (async () => null),
    confirm: confirmImpl || (async () => true),
    requestCloseSheet: () => {
      closeRequests += 1;
      return !state.updateInstalling;
    },
    syncUpdateBadge: () => { badgeSyncs += 1; },
    syncAboutUpdate: () => { aboutSyncs += 1; },
    setTimeout: fakeSetTimeout,
    clearTimeout: fakeClearTimeout,
    requestAnimationFrame: (fn) => fakeSetTimeout(fn, 0),
  });

  const sheetCloseGuard = async () => !state.updateInstalling;

  return {
    controller,
    state,
    doc,
    bodyEl,
    advanceTimers,
    sheetCloseGuard,
    getSheetToken: () => sheetToken,
    bumpSheetToken: () => { sheetToken += 1; },
    getCounts: () => ({ badgeSyncs, aboutSyncs, closeRequests }),
  };
}

test("verifying 取消后立即重点安装不触发旧流程", async () => {
  const prepareQueue = [];
  const calls = [];
  const h = createUpdateHarness({
    invokeImpl: (cmd) => {
      calls.push(cmd);
      if (cmd === "prepare_update") {
        const d = deferred();
        prepareQueue.push(d);
        return d.promise;
      }
      if (cmd === "install_update") {
        return Promise.resolve("安装程序已启动");
      }
      return Promise.resolve(null);
    },
  });

  h.controller.renderSheet(h.state.updateInfo, 1);
  const firstInstall = h.controller.startInstall(1);
  await flushMicrotasks();

  assert.equal(h.state.updatePhase, "verifying");
  assert.equal(h.state.updateInstalling, true);
  assert.equal(prepareQueue.length, 1);

  // 用户在 verifying 阶段点击取消
  const cancelBtn = h.doc.querySelector("#update-cancel");
  assert.ok(cancelBtn, "verifying 阶段应渲染取消按钮");
  cancelBtn.click();
  assert.equal(h.state.updatePhase, "idle");
  assert.equal(h.state.updateInstalling, false);

  // 立即重新点击安装并确认
  const secondInstall = h.controller.startInstall(1);
  await flushMicrotasks();
  assert.equal(h.state.updatePhase, "verifying");
  assert.equal(h.state.updateInstalling, true);
  assert.equal(prepareQueue.length, 2, "重点安装应发起第二次 prepare_update");

  // 第一次（已取消）的 prepare_update 晚到，且携带了变化的版本或失败：不得触发 reconfirm / install_update / failed
  prepareQueue[0].resolve({
    version: "9.9.9.9",
    file: "Stale-9.9.9.9.exe",
    size: 999,
    notes: "stale",
  });
  await firstInstall;
  await flushMicrotasks();

  assert.equal(h.state.updatePhase, "verifying", "旧流程不得把新流程打断或回退到 idle");
  assert.equal(h.state.updateInstalling, true);
  assert.equal(h.state.updateInfo.latest, "1.4.0.10", "旧响应不得触发 reconfirm 覆盖版本信息");
  assert.deepEqual(calls, ["prepare_update", "prepare_update"], "旧流程不得调用 install_update");

  // 第二次流程正常推进到完成
  const validPrepared = {
    version: "1.4.0.10",
    file: "Shisui-Setup-1.4.0.10.exe",
    size: 1024,
    notes: "Bug fixes",
  };
  prepareQueue[1].resolve(validPrepared);
  await flushMicrotasks();
  await h.advanceTimers(450);
  assert.equal(prepareQueue.length, 3, "窗口二应发起复核 prepare_update");
  prepareQueue[2].resolve(validPrepared);
  await secondInstall;

  assert.equal(h.state.updatePhase, "done");
  assert.equal(h.state.updateInstalling, false);
  assert.deepEqual(calls, ["prepare_update", "prepare_update", "prepare_update", "install_update"]);
});

test("A/B 清单变更在窗口一与窗口二均触发 reconfirm 且不调用 install_update", async () => {
  // 窗口一：展示 A，首次 prepare 返回 B
  const calls1 = [];
  const h1 = createUpdateHarness({
    invokeImpl: async (cmd) => {
      calls1.push(cmd);
      if (cmd === "prepare_update") {
        return {
          version: "1.4.0.11",
          file: "Shisui-Setup-1.4.0.11.exe",
          size: 2048,
          notes: "Newer version B",
        };
      }
      throw new Error("unexpected " + cmd);
    },
  });

  h1.controller.renderSheet(h1.state.updateInfo, 1);
  await h1.controller.startInstall(1);

  assert.equal(h1.state.updatePhase, "idle");
  assert.equal(h1.state.updateInstalling, false);
  assert.equal(h1.state.updateInfo.latest, "1.4.0.11");
  assert.match(h1.bodyEl.innerHTML, /更新清单已变化/);
  assert.deepEqual(calls1, ["prepare_update"]);

  // 窗口二：首次 prepare 与 A 一致，等待 450ms 后复核返回 B
  let prepareCount = 0;
  const calls2 = [];
  const h2 = createUpdateHarness({
    invokeImpl: async (cmd) => {
      calls2.push(cmd);
      if (cmd === "prepare_update") {
        prepareCount += 1;
        if (prepareCount === 1) {
          return {
            version: "1.4.0.10",
            file: "Shisui-Setup-1.4.0.10.exe",
            size: 1024,
            notes: "Bug fixes",
          };
        }
        return {
          version: "1.4.0.12",
          file: "Shisui-Setup-1.4.0.12.exe",
          size: 4096,
          notes: "Window 2 changed",
        };
      }
      throw new Error("unexpected " + cmd);
    },
  });

  h2.controller.renderSheet(h2.state.updateInfo, 1);
  const p2 = h2.controller.startInstall(1);
  await flushMicrotasks();
  await h2.advanceTimers(450);
  await p2;

  assert.equal(h2.state.updatePhase, "idle");
  assert.equal(h2.state.updateInstalling, false);
  assert.equal(h2.state.updateInfo.latest, "1.4.0.12");
  assert.match(h2.bodyEl.innerHTML, /更新清单已变化/);
  assert.deepEqual(calls2, ["prepare_update", "prepare_update"]);
});

test("done 后设置 updateInstalling=false 解除关闭拦截，且旧 15 秒定时器不污染新会话", async () => {
  const prepared = {
    version: "1.4.0.10",
    file: "Shisui-Setup-1.4.0.10.exe",
    size: 1024,
    notes: "Bug fixes",
  };
  const h = createUpdateHarness({
    invokeImpl: async (cmd) => {
      if (cmd === "prepare_update") return prepared;
      if (cmd === "install_update") return "安装程序已启动，即将关闭";
      return null;
    },
  });

  h.controller.renderSheet(h.state.updateInfo, 1);
  const runPromise = h.controller.startInstall(1);
  await flushMicrotasks();
  assert.equal(await h.sheetCloseGuard(), false, "verifying 阶段禁止关闭");

  await h.advanceTimers(450);
  await runPromise;

  assert.equal(h.state.updatePhase, "done");
  assert.equal(h.state.updateInstalling, false, "进入 done 后必须释放安装锁");
  assert.equal(await h.sheetCloseGuard(), true, "done 后必须解除弹层关闭拦截");

  // 若用户在 15 秒内关闭并重新打开弹层（token 变化），旧 15 秒定时器不得改写新弹层状态
  h.bumpSheetToken();
  h.state.updatePhase = "idle";
  h.controller.renderSheet(h.state.updateInfo, 2);
  const statusAfterReopen = h.doc.querySelector("#update-sheet-status");
  assert.equal(statusAfterReopen.textContent, "");

  await h.advanceTimers(15000);
  assert.equal(statusAfterReopen.textContent, "", "旧 15 秒定时器不得污染新打开的弹层");
});

test("同一次 done 状态超过 15 秒未自动退出时显示手动退出提示", async () => {
  const prepared = {
    version: "1.4.0.10",
    file: "Shisui-Setup-1.4.0.10.exe",
    size: 1024,
    notes: "Bug fixes",
  };
  const h = createUpdateHarness({
    invokeImpl: async (cmd) => {
      if (cmd === "prepare_update") return prepared;
      if (cmd === "install_update") return "安装程序已启动";
      return null;
    },
  });

  h.controller.renderSheet(h.state.updateInfo, 1);
  const runPromise = h.controller.startInstall(1);
  await flushMicrotasks();
  await h.advanceTimers(450);
  await runPromise;

  assert.equal(h.state.updatePhase, "done");
  await h.advanceTimers(15000);
  const statusEl = h.doc.querySelector("#update-sheet-status");
  assert.ok(statusEl);
  assert.match(statusEl.textContent, /安装助手已启动；若软件没有自动关闭，请手动退出后重新打开/);
});

test("Task 7: 四步流程条使用 ol.update-steps-bar 且保留版本对比栏 div.update-flow", () => {
  const h = createUpdateHarness();
  h.controller.renderSheet(h.state.updateInfo, 1);
  assert.match(h.bodyEl.innerHTML, /<ol class="update-steps-bar"[^>]*aria-label="更新步骤">/);
  assert.doesNotMatch(h.bodyEl.innerHTML, /<ol class="update-flow"/);
  assert.match(h.bodyEl.innerHTML, /<div class="update-flow">/);
});

test("reconfirm 后若同版本同文件同大小但 sha256 变化，必须二次拦截且不得安装", async () => {
  let prepareCall = 0;
  let installed = false;
  const h = createUpdateHarness({
    invokeImpl: async (cmd) => {
      if (cmd === "prepare_update") {
        prepareCall += 1;
        return {
          version: "1.4.0.11",
          file: "Shisui-Setup-1.4.0.11.exe",
          size: 2048,
          sha256: prepareCall === 1 ? "a".repeat(64) : "b".repeat(64),
          notes: "reconfirm test",
        };
      }
      if (cmd === "install_update") {
        installed = true;
        return "started";
      }
      return null;
    },
  });
  h.controller.renderSheet(h.state.updateInfo, 1);
  await h.controller.startInstall(1);
  await flushMicrotasks();
  assert.equal(installed, false, "首次切换 B1 应触发 reconfirm");
  assert.equal(h.state.updateInfo.sha256, "a".repeat(64), "reconfirm 必须保留 sha256");

  await h.controller.startInstall(1);
  await flushMicrotasks();
  assert.equal(installed, false, "B1 -> B2 同版本同大小不同 sha256 必须二次拦截");
  assert.equal(h.state.updateInfo.sha256, "b".repeat(64));
});
