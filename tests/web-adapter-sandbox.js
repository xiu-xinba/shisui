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

function makeDocument(options = {}) {
  let metaNode = options.serveToken != null
    ? {
        name: "shisui-serve-token",
        removed: false,
        parentNode: null,
        getAttribute: (attr) => (attr === "content" ? String(options.serveToken) : null),
        remove() {
          this.removed = true;
          metaNode = null;
        },
      }
    : null;
  if (metaNode) metaNode.parentNode = { removeChild() { metaNode.removed = true; metaNode = null; } };
  const pickedQueue = Array.isArray(options.pickedFiles) ? [...options.pickedFiles] : [];
  return {
    _queueFile(file) { pickedQueue.push(file); },
    _getMetaNode() { return metaNode; },
    querySelector: (sel) => {
      if (sel === 'meta[name="shisui-serve-token"]') return metaNode;
      return null;
    },
    querySelectorAll: () => [],
    createElement: (tag) => {
      const listeners = new Map();
      const el = {
        tagName: String(tag || "").toUpperCase(),
        files: [],
        style: {},
        addEventListener(type, fn) {
          if (!listeners.has(type)) listeners.set(type, []);
          listeners.get(type).push(fn);
        },
        remove() {},
        appendChild() {},
        click() {
          if (String(tag).toLowerCase() === "input" && pickedQueue.length > 0) {
            el.files = [pickedQueue.shift()];
            const handlers = listeners.get("change") || [];
            handlers.forEach((fn) => fn());
          }
        },
      };
      return el;
    },
    body: { appendChild() {}, removeChild() {} },
    documentElement: { requestFullscreen: () => Promise.resolve() },
    fullscreenElement: null,
  };
}

const ADAPTER_MODULES = [
  "../src/web-fixtures.js",
  "../src/web-import-model.js",
  "../src/web-adapter.js",
  "../src/bridge.js",
];

function resetAdapterCache() {
  for (const mod of ADAPTER_MODULES) {
    try {
      delete require.cache[require.resolve(mod)];
    } catch (e) {}
  }
}

function installBrowserGlobals(localStorage, options = {}) {
  resetAdapterCache();
  const win = {};
  win.document = options.document || makeDocument(options);
  win.crypto = webcrypto;
  win.setTimeout = setTimeout;
  win.clearTimeout = clearTimeout;
  win.addEventListener = () => {};
  win.removeEventListener = () => {};
  win.localStorage = localStorage;
  if (options.tauriInvoke) {
    win.__TAURI__ = { core: { invoke: options.tauriInvoke } };
  }
  globalThis.window = win;
  globalThis.document = win.document;
  // 固定顺序：fixtures/import-model 先安装到 window，adapter 加载时读取它们。
  require("../src/web-fixtures.js");
  require("../src/web-import-model.js");
  require("../src/web-adapter.js");
  if (options.loadBridge) {
    if (options.fetchImpl) globalThis.fetch = options.fetchImpl;
    require("../src/bridge.js");
  }
}

/** 返回 { adapter, bridge, invoke, fixtures, localStorage, document, queueFile }；每次重建隔离模块状态。 */
function makeDemoAdapter(options = {}) {
  const localStorage = options.localStorage || makeLocalStorage();
  installBrowserGlobals(localStorage, options);
  const adapter = globalThis.window.ShisuiWebAdapter;
  if (!adapter || typeof adapter.invoke !== "function") {
    throw new Error("web-adapter.js 未安装 ShisuiWebAdapter");
  }
  return {
    adapter,
    bridge: globalThis.window.ShisuiBridge || null,
    invoke: (cmd, args) => adapter.invoke(cmd, args),
    fixtures: globalThis.window.ShisuiWebFixtures,
    localStorage,
    document: globalThis.document,
    queueFile: (file) => globalThis.document._queueFile(file),
  };
}

module.exports = { makeDemoAdapter, makeDocument, makeLocalStorage, resetAdapterCache };
