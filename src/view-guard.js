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

  /**
   * 只允许绝对 http/https 外链。esc() 只转义字符、不过滤协议，javascript: 仍会执行；
   * 不安全时返回空串，由调用方降级为纯文本。
   */
  function safeHref(url) {
    const raw = String(url ?? "").trim();
    return /^https?:\/\//i.test(raw) ? raw : "";
  }

  /**
   * 只接受 base64 图片 data URL（OCR 原图预览）。其余一律拒绝，
   * 避免把后端返回的字符串直接拼进 src 属性。
   */
  function safeImageSrc(url) {
    const raw = String(url ?? "").trim();
    return /^data:image\/(png|jpeg|jpg|bmp|gif|webp);base64,[A-Za-z0-9+/=]+$/i.test(raw) ? raw : "";
  }

  /**
   * T3 渲染边界：后台异步结果是否允许写只读容器。
   * 调用方把 DOM 事实（属性/子控件/焦点）传进来；本函数保持纯函数。
   */
  function canRedrawReadOnly(s) {
    if (!s) return false;
    return Boolean(
      s.markedReadOnly === true &&
      s.markedForm !== true &&
      s.containsForm !== true &&
      s.containsEditable !== true &&
      s.activeInside !== true
    );
  }

  /**
   * T3 渲染边界：是否允许重建表单编辑容器（innerHTML）。
   * 有未保存草稿或焦点仍在编辑区时只允许显式强制重建（确认放弃/保存成功等）。
   */
  function canRedrawEditor(s) {
    if (!s) return false;
    return Boolean(s.force === true || (s.dirty !== true && s.activeInside !== true));
  }

  return {
    createRevisionGate,
    aiResultAllowed,
    safeHref,
    safeImageSrc,
    canRedrawReadOnly,
    canRedrawEditor,
  };
});
