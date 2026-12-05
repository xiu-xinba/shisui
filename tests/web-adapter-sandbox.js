"use strict";
/* node:test 用：在 Node 里加载演示层（web-fixtures / web-import-model / web-adapter），
   提供与浏览器 demo 一致的 window/localStorage/crypto/document，直接调用演示适配器。
   实现方式：把最小 window/document 挂到 globalThis 后 require 三个浏览器脚本
   （它们按 `typeof window !== "undefined"` 安装到 window）。每个实例独立存储。 */
const webcrypto = require("node:crypto").webcrypto;

function makeLocalStorage() {
  const store = new Map();
  return {
    getItem: (key) => (store.has(String(key)) ? store.get(String(key)) : null),
    setItem: (key, value) => { store.set(String(key), String(value)); },
    removeItem: (key) => { store.delete(String(key)); },
    clear: () => store.clear(),
    key: (index) => Array.from(store.keys())[index] ?? null,
    get length() { return store.size; },
  };
}

function makeDocument() {
  return {
    querySelector: () => null,
    querySelectorAll: () => [],
    createElement: () => ({ addEventListener() {}, remove() {}, click() {}, style: {}, appendChild() {} }),
    body: { appendChild() {}, removeChild() {} },
    documentElement: { requestFullscreen: () => Promise.resolve() },
    fullscreenElement: null,
  };
}

function installBrowserGlobals(localStorage) {
  const win = {};
  win.document = makeDocument();
  win.crypto = webcrypto;
  win.setTimeout = setTimeout;
  win.clearTimeout = clearTimeout;
  win.addEventListener = () => {};
  win.removeEventListener = () => {};
  win.localStorage = localStorage;
  globalThis.window = win;
  globalThis.document = win.document;
  // 固定顺序：fixtures/import-model 先安装到 window，adapter 加载时读取它们。
  require("../src/web-fixtures.js");
  require("../src/web-import-model.js");
  require("../src/web-adapter.js");
}

/** 返回 { adapter, invoke, fixtures, localStorage }；错误与浏览器一致（字符串）。 */
function makeDemoAdapter() {
  const localStorage = makeLocalStorage();
  if (!globalThis.window || !globalThis.window.ShisuiWebAdapter) {
    installBrowserGlobals(localStorage);
  }
  // 同一进程内的多个实例共享适配器代码，但存储各自独立（等价不同浏览器 profile）。
  globalThis.window.localStorage = localStorage;
  const adapter = globalThis.window.ShisuiWebAdapter;
  if (!adapter || typeof adapter.invoke !== "function") {
    throw new Error("web-adapter.js 未安装 ShisuiWebAdapter");
  }
  return {
    adapter,
    invoke: (cmd, args) => adapter.invoke(cmd, args),
    fixtures: globalThis.window.ShisuiWebFixtures,
    localStorage,
  };
}

module.exports = { makeDemoAdapter };
