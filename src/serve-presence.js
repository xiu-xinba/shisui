(function () {
  'use strict';
  // 只有 --serve-web 注入的页面才启用 presence；普通 --serve/demo 不加载此脚本。
  const presenceMeta = document.querySelector('meta[name="shisui-serve-presence"]');
  if (!presenceMeta) return;
  const tokenMeta = document.querySelector('meta[name="shisui-serve-token"]');
  if (!tokenMeta) return;

  let controller = null;
  let retryTimer = null;
  let stopped = false;
  let generation = 0;

  async function connect(gen) {
    if (stopped || gen !== generation) return;
    const localController = new AbortController();
    controller = localController;
    try {
      const response = await fetch('/api/serve-presence', {
        method: 'GET',
        cache: 'no-store',
        credentials: 'omit',
        headers: { 'x-shisui-token': tokenMeta.getAttribute('content') || '' },
        signal: localController.signal,
      });
      if (!response.ok || !response.body) throw new Error('presence unavailable');
      const reader = response.body.getReader();
      for (;;) {
        const chunk = await reader.read();
        if (chunk.done) break;
      }
    } catch (_) {
      // 页面仍存活时短暂重连；真正关闭页面会 stop/abort，不再重连。
    }
    if (controller === localController) controller = null;
    if (stopped || gen !== generation) return;
    retryTimer = setTimeout(function () {
      retryTimer = null;
      connect(gen);
    }, 500);
  }

  function stop() {
    stopped = true;
    generation += 1;
    if (retryTimer !== null) {
      clearTimeout(retryTimer);
      retryTimer = null;
    }
    if (controller) {
      const pending = controller;
      controller = null;
      pending.abort();
    }
  }

  window.addEventListener('pagehide', stop);
  window.addEventListener('pageshow', function (event) {
    if (event.persisted) {
      stopped = false;
      connect(generation);
    }
  });
  connect(generation);
})();
