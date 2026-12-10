(function (root, factory) {
  if (typeof module === "object" && module.exports) module.exports = factory();
  else root.LM = factory();
})(typeof globalThis !== "undefined" ? globalThis : this, function () {
  "use strict";

  function pageStatus(input) {
    const o = input || {};
    const affected = o.affected || "行情、估值、技术观察";
    if (o.demo) {
      return {
        kind: "demo",
        reason: "网页演示数据（非实时）",
        affected: "",
        primary: null,
        secondary: null,
        details: "",
      };
    }
    if (o.marketLoading && !o.market) {
      return {
        kind: "loading",
        reason: "正在获取行情…",
        affected,
        primary: null,
        secondary: null,
        details: "",
      };
    }
    if (o.marketError) {
      const stale = !!o.market;
      return {
        kind: stale ? "stale" : "error",
        reason: stale
          ? `行情刷新失败，当前显示 ${o.market.trade_date || "上次"} 的数据`
          : "行情读取失败",
        affected: stale ? "行情、估值、技术观察（显示上次数据）" : affected,
        primary: { label: "重试行情", action: "retry-market" },
        secondary: { label: "数据与缓存", action: "open-data" },
        details: String(o.marketError || ""),
      };
    }
    if (o.packStatusError) {
      return {
        kind: "partial",
        reason: "本地 Pack 状态读取失败",
        affected: "离线数据与来源",
        primary: { label: "重试", action: "retry-pack" },
        secondary: { label: "数据与缓存", action: "open-data" },
        details: String(o.packStatusError || ""),
      };
    }
    return null;
  }

  function metricKind(value, opts) {
    const o = opts || {};
    if (o.stale) return "stale";
    if (o.missing || value == null) return "missing";
    // 布尔值与空串不是数值零：Number("")/Number(false) 都是 0，不能因此算“真实零值”。
    if (typeof value === "boolean") return "missing";
    if (typeof value === "string" && value.trim() === "") return "missing";
    const n = Number(value);
    if (!Number.isFinite(n)) return "missing";
    return n === 0 ? "zero" : "value";
  }

  function metricNote(kind, opts) {
    const o = opts || {};
    if (kind === "stale") return `旧缓存${o.staleAsOf ? ` · 截至 ${o.staleAsOf}` : ""}`;
    if (kind === "missing") return o.reason || "缺少输入";
    if (kind === "zero") return o.zeroNote || "真实零值";
    return "";
  }

  return { pageStatus, metricKind, metricNote };
});
