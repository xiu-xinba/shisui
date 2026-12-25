"use strict";
// Real-browser regression for --serve-web presence: a headless Edge page must keep
// the local server alive and closing the browser must make it exit 0 within 5s.
// Usage: node scripts/test_serve_web_edge.js [path/to/shisui.exe]
const { spawn, execFileSync } = require("node:child_process");
const fs = require("node:fs");
const path = require("node:path");

const repo = path.resolve(__dirname, "..");
const exe = path.resolve(process.argv[2] || path.join(repo, "src-tauri", "target", "release", "shisui.exe"));
const edge = process.env.SHISUI_EDGE_PATH || "C:\\Program Files (x86)\\Microsoft\\Edge\\Application\\msedge.exe";
const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
const run = path.join(repo, "target", "serve-web-edge-test-" + Date.now() + "-" + Math.floor(Math.random() * 100000));
const appdata = path.join(run, "appdata");
const profile = path.join(run, "edge-profile");
let server = null, browser = null, ws = null;
let serverExit = null, serverExitAt = null;
let failed = false;

function killTree(pid) {
  try { execFileSync("taskkill", ["/PID", String(pid), "/T", "/F"], { stdio: "ignore" }); } catch {}
}
function fail(message) {
  failed = true;
  console.error("SERVE_WEB_EDGE_FAIL: " + message);
  process.exitCode = 1;
}
async function main() {
  if (!fs.existsSync(exe)) throw new Error("missing exe: " + exe);
  if (!fs.existsSync(edge)) throw new Error("missing Edge: " + edge);
  fs.mkdirSync(appdata, { recursive: true });
  fs.mkdirSync(profile, { recursive: true });
  server = spawn(exe, ["--serve-web", "--no-open", "--port", "0"], {
    env: { ...process.env, APPDATA: appdata, SHISUI_SERVE_WEB_NO_DIALOG: "1" },
    windowsHide: true, stdio: ["ignore", "pipe", "pipe"],
  });
  server.stderr.on("data", (d) => { const s = String(d).trim(); if (s) console.error("[server]", s); });
  server.on("exit", (code) => { serverExit = code; serverExitAt = Date.now(); });
  const ready = await new Promise((resolve, reject) => {
    let buf = ""; const timer = setTimeout(() => reject(new Error("serve-web ready timeout: " + buf)), 20000);
    server.stdout.on("data", (d) => {
      buf += String(d);
      const m = buf.match(/SHISUI_SERVE_READY (http:\/\/127\.0\.0\.1:\d+\/)/);
      if (m) { clearTimeout(timer); resolve(m[1]); }
    });
    server.on("exit", (code) => { clearTimeout(timer); reject(new Error("serve-web exited before ready: " + code + " " + buf)); });
  });
  const port = new URL(ready).port;
  console.log("EDGE_TEST_SERVE_READY=" + ready + " PID=" + server.pid);

  browser = spawn(edge, [
    "--headless=new", "--disable-gpu", "--no-first-run", "--no-default-browser-check",
    "--disable-extensions", "--remote-allow-origins=*",
    "--user-data-dir=" + profile, "--remote-debugging-port=0", ready,
  ], { windowsHide: true, stdio: ["ignore", "ignore", "pipe"] });
  browser.stderr.on("data", () => {});

  let debugPort = null;
  for (let i = 0; i < 80 && !debugPort; i++) {
    await sleep(250);
    const portFile = path.join(profile, "DevToolsActivePort");
    if (fs.existsSync(portFile)) {
      const first = fs.readFileSync(portFile, "utf8").split(/\r?\n/)[0].trim();
      if (/^\d+$/.test(first)) debugPort = Number(first);
    }
  }
  if (!debugPort) throw new Error("Edge DevTools port not available");
  let target = null;
  for (let i = 0; i < 80 && !target; i++) {
    await sleep(250);
    try {
      const targets = await (await fetch(`http://127.0.0.1:${debugPort}/json/list`)).json();
      target = targets.find((t) => t.type === "page" && String(t.url) === ready);
    } catch {}
  }
  if (!target) throw new Error("page target not found");

  ws = new WebSocket(target.webSocketDebuggerUrl);
  await new Promise((resolve, reject) => { ws.onopen = resolve; ws.onerror = () => reject(new Error("CDP WebSocket failed")); });
  let nextId = 1; const pending = new Map();
  ws.onmessage = (m) => {
    const msg = JSON.parse(String(m.data));
    if (msg.id && pending.has(msg.id)) { const p = pending.get(msg.id); pending.delete(msg.id); p.resolve(msg); }
  };
  const send = (method, params = {}) => new Promise((resolve, reject) => {
    const id = nextId++; pending.set(id, { resolve, reject });
    ws.send(JSON.stringify({ id, method, params }));
    setTimeout(() => { if (pending.has(id)) { pending.delete(id); reject(new Error("CDP timeout: " + method)); } }, 8000);
  });
  await send("Runtime.enable");
  await send("Page.enable");
  const evalJs = async (expression) => {
    const r = await send("Runtime.evaluate", { expression, awaitPromise: true, returnByValue: true });
    if (r.result && r.result.exceptionDetails) throw new Error("page eval failed: " + JSON.stringify(r.result.exceptionDetails));
    return r.result && r.result.result ? r.result.result.value : undefined;
  };
  let page = null;
  for (let i = 0; i < 40; i++) {
    await sleep(250);
    page = await evalJs(`({ ready: document.readyState, title: document.title, presence: !!document.querySelector("meta[name=shisui-serve-presence]"), tokenMeta: !!document.querySelector("meta[name=shisui-serve-token]"), scripts: [...document.scripts].map((s) => s.getAttribute("src") || "") })`);
    if (page && page.ready === "complete" && page.presence && page.title === "拾穗 · 持仓参谋") break;
  }
  if (!page || page.ready !== "complete" || !page.presence || page.title !== "拾穗 · 持仓参谋") throw new Error("page did not load: " + JSON.stringify(page));
  if (page.tokenMeta) throw new Error("bridge.js did not consume/remove the token meta");
  const presenceIndex = page.scripts.indexOf("/serve-presence.js");
  const bridgeIndex = page.scripts.findIndex((s) => s.endsWith("bridge.js"));
  if (presenceIndex < 0 || bridgeIndex < 0 || presenceIndex > bridgeIndex) throw new Error("presence script must execute before bridge.js: " + JSON.stringify(page.scripts));
  console.log("EDGE_PAGE_LOADED=OK TITLE=" + page.title + " TOKEN_META_CONSUMED=OK SCRIPT_ORDER=OK");

  await sleep(1200);
  if (serverExit !== null) throw new Error("serve-web exited while browser page was still open: " + serverExit);
  console.log("EDGE_PAGE_OPEN_SERVER_ALIVE=OK");

  const closeAt = Date.now();
  const closeResult = await send("Browser.close");
  void closeResult;
  await sleep(300);
  if (browser && browser.exitCode === null) killTree(browser.pid);
  let waited = 0;
  while (serverExit === null && waited < 5000) { await sleep(100); waited += 100; }
  if (serverExit === null) throw new Error("serve-web did not auto-exit within 5s after browser close");
  if (serverExit !== 0) throw new Error("serve-web auto-exit code was " + serverExit);
  const elapsed = serverExitAt - closeAt;
  if (elapsed > 5000) throw new Error("serve-web exit too slow: " + elapsed + "ms");
  console.log("EDGE_LAST_TAB_CLOSE_EXIT_CODE=0 ELAPSED_MS=" + elapsed);
}

(async () => {
  try { await main(); } catch (e) { fail(e && e.stack || String(e)); }
  finally {
    try { if (ws) ws.close(); } catch {}
    try { if (browser && browser.exitCode === null) killTree(browser.pid); } catch {}
    try { if (server && serverExit === null) killTree(server.pid); } catch {}
    await sleep(400);
    try { fs.rmSync(run, { recursive: true, force: true }); } catch {}
  }
  if (!failed) console.log("SERVE_WEB_EDGE_TEST_OK");
})();
