(function () {
  'use strict';
  // 只有 --serve-web 注入的页面才启用 presence；普通 --serve/demo 不加载此脚本。
  const presenceMeta = document.querySelector('meta[name="shisui-serve-presence"]');
  if (!presenceMeta) return;
  const tokenMeta = document.querySelector('meta[name="shisui-serve-token"]');
  if (!tokenMeta) return;
  // 立即提取字符串副本，不保留已从 DOM 移除的 meta 节点引用。
  const serveToken = String(tokenMeta.getAttribute('content') || '').trim();
  if (!serveToken) return;

  const LEADER_LOCK = 'shisui-serve-presence-leader';
  let controller = null;
  let lockController = null;
  let releaseLeader = null;
  let retryTimer = null;
  let stopped = false;
  let generation = 0;
  let streamGeneration = 0;

  function stopStream() {
    streamGeneration += 1;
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

  async function connect(gen, sGen) {
    if (stopped || gen !== generation || sGen !== streamGeneration) return;
    const localController = new AbortController();
    controller = localController;
    try {
      const response = await fetch('/api/serve-presence', {
        method: 'GET',
        cache: 'no-store',
        credentials: 'omit',
        headers: { 'x-shisui-token': serveToken },
        signal: localController.signal,
      });
      if (!response.ok || !response.body) throw new Error('presence unavailable');
      const reader = response.body.getReader();
      for (;;) {
        const chunk = await reader.read();
        if (chunk.done) break;
      }
    } catch (_) {
      // 页面仍存活且仍是活跃 leader 时短暂重连；真正关闭或让位后会 abort，不再重连。
    }
    if (controller === localController) controller = null;
    if (stopped || gen !== generation || sGen !== streamGeneration) return;
    retryTimer = setTimeout(function () {
      retryTimer = null;
      connect(gen, sGen);
    }, 500);
  }

  function startStream(gen) {
    stopStream();
    connect(gen, streamGeneration);
  }

  function waitForLeadership(gen, locks) {
    if (stopped || gen !== generation) return;
    const localLockController = new AbortController();
    lockController = localLockController;
    try {
      locks.request(
        LEADER_LOCK,
        { signal: localLockController.signal },
        function () {
          if (lockController === localLockController) lockController = null;
          if (stopped || gen !== generation) return Promise.resolve();
          return new Promise(function (resolve) {
            releaseLeader = resolve;
            startStream(gen);
          });
        }
      ).catch(function (err) {
        if (lockController === localLockController) lockController = null;
        if (stopped || gen !== generation) return;
        if (!err || err.name !== 'AbortError') {
          startStream(gen);
        }
      });
    } catch (_) {
      if (lockController === localLockController) lockController = null;
      startStream(gen);
    }
  }

  function start(gen) {
    // 同步抢占首条 presence 连接，避免被页面底部 app.js 的并发 /api/invoke 挤出 HTTP/1.1 连接槽。
    startStream(gen);
    const locks = typeof navigator !== 'undefined' && navigator && navigator.locks;
    if (!locks || typeof locks.request !== 'function') return;

    // 确认本标签是否为唯一 leader：
    // - 拿到锁：保留刚建立的 SSE 并持锁直至关闭；
    // - 未拿到锁（已有其他 leader 标签）：立即中止临时探测流并排队等锁，保证多标签稳态仅占 1 条 HTTP/1.1 连接。
    try {
      locks.request(LEADER_LOCK, { ifAvailable: true }, function (lock) {
        if (stopped || gen !== generation) return Promise.resolve();
        if (!lock) {
          stopStream();
          waitForLeadership(gen, locks);
          return Promise.resolve();
        }
        return new Promise(function (resolve) {
          releaseLeader = resolve;
        });
      }).catch(function () {
        // Web Locks 受限时保留已启动的直连流，确保不漏报页面存活。
      });
    } catch (_) {
      // 同上，保留已启动的直连流。
    }
  }

  function stop() {
    stopped = true;
    generation += 1;
    stopStream();
    if (lockController) {
      const pendingLock = lockController;
      lockController = null;
      pendingLock.abort();
    }
    if (releaseLeader) {
      const done = releaseLeader;
      releaseLeader = null;
      done();
    }
  }

  window.addEventListener('pagehide', stop);
  window.addEventListener('pageshow', function (event) {
    if (event.persisted) {
      stopped = false;
      start(generation);
    }
  });
  start(generation);
})();
