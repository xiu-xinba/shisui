/* 视图请求守卫：纯函数模块、无 DOM、无全局 state。
   浏览器挂 window.ShisuiViewGuard，Node 下 module.exports。
   语义（与 app.js 的信号计算一致）：请求绑定 (代次 seq, 数据版本 rev)；
   返回结果只有在「代次仍是最新 且 版本未变」时才被接受——
   旧请求的成功结果不得覆盖新版本数据，旧请求失败也不得清空新版本已成功的结果。 */
(function (root, factory) {
  "use strict";
  const api = factory();
  if (typeof module === "object" && module.exports) module.exports = api;
  if (root) root.ShisuiViewGuard = api;
})(typeof window !== "undefined" ? window : null, function () {
  "use strict";

  function createRevisionGate() {
    let seq = 0;
    return {
      /** 发起新请求：绑定当前数据版本，代次自增。 */
      next(rev) {
        seq += 1;
        return { seq, rev };
      },
      /**
       * 结果是否可提交：该请求仍是最新代次，且其绑定的版本等于当前版本。
       * 旧代次（已有更新请求）或版本已变（持仓又改了）→ false。
       */
      accept(req, currentRev) {
        return Boolean(req) && req.seq === seq && req.rev === currentRev;
      },
      /** 显式作废进行中的请求（如视图销毁）；下一次 next() 会拿到更新的代次。 */
      invalidate() {
        seq += 1;
      },
    };
  }

  /**
   * A3：AI 解读/配置晚到响应的统一判据。
   * 只有「弹层代次仍最新 + 持仓版本未变 + 信号版本与持仓一致 + 目标节点仍连接」
   * 时才允许回填或发送；任一变化都丢弃旧响应。
   */
  function aiResultAllowed(s) {
    if (!s) return false;
    return (
      Number(s.requestSeq) === Number(s.currentSeq) &&
      Number(s.revAtOpen) === Number(s.holdingsRev) &&
      Number(s.signalsRev) === Number(s.holdingsRev) &&
      s.sheetConnected !== false
    );
  }

  return { createRevisionGate, aiResultAllowed };
});
