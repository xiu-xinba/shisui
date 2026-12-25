/* 桌面 / 本地服务 / 静态预览三态调用桥：app.js 只依赖 window.ShisuiBridge。
   - tauri：window.__TAURI__.core.invoke；
   - serve：本机 --serve 页面（带 serve-token meta），POST /api/invoke；
   - demo：普通浏览器（file:// 或无 token 的 http 静态页），走 web-adapter 的演示数据。
   token 只在加载时从 meta 读取一次，保存在闭包里；不写存储、不打印、不拼 URL。 */
(function () {
  "use strict";
  const tauri = window.__TAURI__ && window.__TAURI__.core ? window.__TAURI__.core.invoke : null;
  const tokenMeta = document.querySelector('meta[name="shisui-serve-token"]');
  const serveToken = tokenMeta ? String(tokenMeta.getAttribute("content") || "") : "";
  if (tokenMeta) {
    if (typeof tokenMeta.remove === "function") tokenMeta.remove();
    else if (tokenMeta.parentNode) tokenMeta.parentNode.removeChild(tokenMeta);
  }
  const runtime = typeof tauri === "function" ? "tauri" : tokenMeta ? "serve" : "demo";
  const isWeb = runtime !== "tauri";
  const isDemo = runtime === "demo";
  const isServe = runtime === "serve";
  const LOCAL_SERVE_COMMANDS = new Set([
    "pick_holdings_file",
    "parse_holdings_file",
    "is_fullscreen",
    "toggle_fullscreen",
    "exit_fullscreen",
  ]);

  function adapter() {
    const api = window.ShisuiWebAdapter;
    if (!api) throw "浏览器本地能力未加载，请刷新页面";
    return api;
  }

  async function postInvoke(cmd, args) {
    let response;
    try {
      response = await fetch("/api/invoke", {
        method: "POST",
        headers: {
          "Content-Type": "application/json",
          "X-Shisui-Token": serveToken,
        },
        body: JSON.stringify({ cmd, args: args == null ? {} : args }),
      });
    } catch (e) {
      throw "本地服务连接中断，请确认 --serve 仍在运行";
    }
    if (response.status === 401) {
      throw "本地服务令牌无效或已过期，请刷新页面（重启 --serve 后必须刷新）";
    }
    if (response.status === 403) throw "本地服务拒绝了请求来源";
    if (response.status === 413) throw "请求体过大";
    if (response.status === 415) throw "请求格式不被本地服务接受";
    if (!response.ok) {
      throw `本地服务请求失败（HTTP ${response.status}${response.statusText ? " " + response.statusText : ""}）`;
    }
    let payload;
    try {
      payload = await response.json();
    } catch (e) {
      throw "本地服务返回格式异常";
    }
    if (!payload || typeof payload.ok !== "boolean") throw "本地服务返回格式异常";
    if (payload.ok) return payload.data;
    throw String(payload.error || "本地服务返回业务失败");
  }

  function invoke(cmd, args) {
    if (runtime === "tauri") return tauri(cmd, args);
    if (runtime === "serve") {
      if (LOCAL_SERVE_COMMANDS.has(cmd)) {
        try {
          return Promise.resolve(adapter().invoke(cmd, args));
        } catch (e) {
          return Promise.reject(String(e));
        }
      }
      return postInvoke(cmd, args);
    }
    // demo：普通浏览器走 web-adapter；脚本缺失时明确报错，不伪造成功。
    if (!window.ShisuiWebAdapter) {
      return Promise.reject("web-adapter.js 未加载；请刷新页面或检查脚本是否完整");
    }
    return window.ShisuiWebAdapter.invoke(cmd, args);
  }

  function resetDemoData() {
    if (runtime === "tauri") return Promise.resolve(null);
    if (runtime === "serve") {
      return Promise.reject("本地服务模式不提供演示数据重置");
    }
    if (!window.ShisuiWebAdapter) {
      return Promise.reject("web-adapter.js 未加载；请刷新页面或检查脚本是否完整");
    }
    return Promise.resolve(window.ShisuiWebAdapter.resetDemoData());
  }

  function subscribeAdvisorStream(onEvent) {
    if (typeof onEvent !== "function") return () => {};
    if (runtime === "tauri") {
      const listen = window.__TAURI__ && window.__TAURI__.event && window.__TAURI__.event.listen;
      if (typeof listen !== "function") return () => {};
      let disposed = false;
      let unlisten = null;
      Promise.resolve(listen("advisor-stream", (ev) => {
        if (!disposed && ev && ev.payload) onEvent(ev.payload);
      })).then((fn) => {
        if (disposed) {
          if (typeof fn === "function") fn();
        } else {
          unlisten = fn;
        }
      }).catch(() => {});
      return () => {
        disposed = true;
        if (typeof unlisten === "function") unlisten();
      };
    }
    if (runtime === "serve") {
      const controller = typeof AbortController === "function" ? new AbortController() : null;
      let stopped = false;
      const connect = async () => {
        try {
          const resp = await fetch("/api/advisor-stream", {
            method: "GET",
            headers: { "X-Shisui-Token": serveToken },
            signal: controller ? controller.signal : undefined,
          });
          if (!resp.ok || !resp.body || typeof resp.body.getReader !== "function") return;
          const reader = resp.body.getReader();
          const decoder = new TextDecoder("utf-8");
          let buf = "";
          while (!stopped) {
            const { value, done } = await reader.read();
            if (done) break;
            buf += decoder.decode(value, { stream: true });
            const blocks = buf.split("\n\n");
            buf = blocks.pop() || "";
            for (const block of blocks) {
              const dataLines = block
                .split(/\r?\n/)
                .filter((line) => line.startsWith("data:"))
                .map((line) => line.slice(5).trim());
              if (!dataLines.length) continue;
              try {
                onEvent(JSON.parse(dataLines.join("\n")));
              } catch (e) {
                // 忽略无法解析的流片段
              }
            }
          }
        } catch (e) {
          // 中断或断开时安静退出
        }
      };
      connect();
      return () => {
        stopped = true;
        if (controller) controller.abort();
      };
    }
    return () => {};
  }

  window.ShisuiBridge = { runtime, isWeb, isDemo, isServe, invoke, resetDemoData, subscribeAdvisorStream };
})();
