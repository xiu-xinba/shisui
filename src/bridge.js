/* 桌面 / 网页统一调用桥：app.js 只依赖 window.ShisuiBridge。
   - Tauri 环境：invoke 直接转发 window.__TAURI__.core.invoke，isWeb=false；
   - 普通浏览器：invoke 转发 window.ShisuiWebAdapter，isWeb=true。
   本文件不改变任何桌面命令行为，只做一层薄转发。 */
(function () {
  "use strict";
  const tauri = window.__TAURI__ && window.__TAURI__.core ? window.__TAURI__.core.invoke : null;
  const isWeb = typeof tauri !== "function";

  function invoke(cmd, args) {
    if (!isWeb) return tauri(cmd, args);
    if (!window.ShisuiWebAdapter) {
      return Promise.reject("web-adapter.js 未加载；网页预览无法执行该操作。");
    }
    return window.ShisuiWebAdapter.invoke(cmd, args);
  }

  function resetDemoData() {
    if (!isWeb) return Promise.resolve(null);
    if (!window.ShisuiWebAdapter) return Promise.reject("web-adapter.js 未加载；无法重置演示数据。");
    return Promise.resolve(window.ShisuiWebAdapter.resetDemoData());
  }

  window.ShisuiBridge = { isWeb, invoke, resetDemoData };
})();
