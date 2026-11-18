/* 研判展示层（1.2.13 起）：纯展示映射，无 DOM、无全局 state。
   浏览器挂 window.ShisuiResearchModel，Node 下 module.exports。

   市场结论一律来自后端价值研判模块（market.review：规则版本/状态/原因码）；
   本文件只做格式化与状态文案映射，**不复算任何市场结论**（任务书约束：
   JS 只展示，不另算市场结论）。技术指标亦为后端输出的「技术观察」事实，
   不含加仓/减仓结论或仓位比例。 */
(function (root, factory) {
  "use strict";
  const api = factory();
  if (typeof module === "object" && module.exports) module.exports = api;
  if (root) root.ShisuiResearchModel = api;
})(typeof window !== "undefined" ? window : null, function () {
  "use strict";

  function fmtPct(v) {
    return `${v >= 0 ? "+" : ""}${(v * 100).toFixed(2)}%`;
  }

  /** 状态文案（与 Rust 端 status_label 一致）。 */
  function statusLabel(status) {
    switch (status) {
      case "available": return "可用";
      case "stale": return "过期";
      case "missing": return "缺失";
      case "insufficient_sample": return "样本不足";
      case "not_applicable": return "不适用";
      default: return "未知";
    }
  }

  /** 技术语气文案。 */
  function toneLabel(tone) {
    switch (tone) {
      case "strong": return "偏强";
      case "weak": return "偏弱";
      case "neutral": return "中性";
      default: return "—";
    }
  }

  function toneClass(tone) {
    switch (tone) {
      case "strong": return "up";    // A股语义：偏强=红
      case "weak": return "down";    // 偏弱=绿
      default: return "hold";
    }
  }

  function fmtPctOrNull(v, digits = 0) {
    if (v == null || !Number.isFinite(v)) return "—";
    return `${(v * 100).toFixed(digits)}%`;
  }

  /**
   * 从后端快照生成展示模型：review + 少量展示性事实（点位背景/指数当日）。
   * 不新增规则、不改写状态；review 缺失时如实标记「模块未运行」。
   */
  function researchModel(market) {
    const m = market;
    if (!m) return null;
    const review = m.review && m.review.rule_version ? m.review : null;
    const peRows = review ? review.pe || [] : [];
    const marketObs = review ? review.market || [] : [];
    const conflicts = review ? review.conflicts || [] : [];
    const spreads = review
      ? { dividend: review.dividend_spread, earnings: review.earnings_spread }
      : null;
    const hsCloses = (m.idx_points || []).map((p) => p.close);
    const hsRet60 = hsCloses.length > 61
      ? hsCloses[hsCloses.length - 1] / hsCloses[hsCloses.length - 61] - 1
      : null;
    return {
      m,
      review,
      peRows,
      marketObs,
      conflicts,
      spreads,
      badge: review ? review.badge : "证据模块未运行",
      summary: review
        ? review.summary
        : "价值研判模块未运行：本快照无市场观察，请刷新行情。",
      ruleVersion: review ? review.rule_version : null,
      evalDate: review ? review.eval_date : null,
      hsRet60,
      margin: m.margin || null,
      etfVol: m.etf_vol_pct ?? null,
      spread: m.spread20 ?? null,
      valuations: m.valuations || [],
      erp: m.erp || null,
      bond10: m.bond10 ?? null,
      bondAsOf: m.bond_as_of || null,
      div: m.dividend || null,
    };
  }

  /** PE 行展示行：事实数值/窗口/样本/分位/分档/截至/状态/原因码（全部透传后端）。 */
  function peSentence(p) {
    if (!p) return "—";
    const pct = p.status === "available" && p.pct != null
      ? `${(p.pct * 100).toFixed(0)}%（${p.band || "—"}）`
      : "未知（不出分档）";
    const staleNote = p.status === "stale" ? "，数据过期" : "";
    return `${p.name} PE 分位 ${pct}（截至 ${p.as_of || "—"}，样本 ${p.sample}${staleNote}）`;
  }

  /** 价差展示行：同日事实 + 状态；历史不足时如实写「仅数值」。 */
  function spreadSentence(key, s) {
    if (!s) return "—";
    if (s.value == null || !Number.isFinite(s.value)) {
      return `${spreadName(key)}：数据缺失，未知（原因码 ${s.reason || "—"}）`;
    }
    const asOf = s.as_of || "—";
    const pctPart = s.pct != null && Number.isFinite(s.pct)
      ? `，历史分位 ${(s.pct * 100).toFixed(0)}%`
      : `，共同日期历史仅 ${s.history_len} 个样本，只给数值不给分位`;
    const stalePart = s.status === "stale" ? "，数据过期" : "";
    return `${spreadName(key)} ${s.value >= 0 ? "+" : ""}${s.value.toFixed(2)} 个百分点（截至 ${asOf}${pctPart}${stalePart}）`;
  }

  function spreadName(key) {
    return key === "dividend" ? "股息率差" : "盈利收益率差";
  }

  /**
   * 组合统计（纯算术）：市值/成本/浮盈各自覆盖有效字段；缺成本不当 0 成本。
   * signals 为后端技术观察（v.tech）；覆盖率只统计有技术观察的持仓，
   * 不再产生评分或均分。
   */
  function portfolioStats(rows, signals) {
    const price = {};
    (signals || []).forEach((v) => {
      if (v.tech && v.tech.metrics && v.tech.metrics.last_close > 0) {
        price[String(v.holding.code).trim()] = v.tech.metrics.last_close;
      }
    });
    let mv = 0;
    let cost = 0;
    let pnlMv = 0;
    let pnlCost = 0;
    let pnlCount = 0;
    let missingPrice = 0;
    let missingCost = 0;
    const coverage = { total: 0, observed: 0, strong: 0, weak: 0, neutral: 0 };
    (rows || []).forEach((r) => {
      const shares = Number(r.shares) || 0;
      const p = price[String(r.code).trim()];
      const hasPrice = shares > 0 && Number(p) > 0;
      const hasCost = shares > 0 && Number(r.cost) > 0;
      if (hasPrice) mv += shares * p;
      else if (shares > 0) missingPrice += 1;
      if (hasCost) cost += shares * Number(r.cost);
      else if (shares > 0) missingCost += 1;
      if (hasPrice && hasCost) {
        pnlMv += shares * p;
        pnlCost += shares * Number(r.cost);
        pnlCount += 1;
      }
    });
    (signals || []).forEach((v) => {
      if (!v || !v.tech) return;
      coverage.total += 1;
      coverage.observed += 1;
      if (v.tech.tone === "strong") coverage.strong += 1;
      else if (v.tech.tone === "weak") coverage.weak += 1;
      else coverage.neutral += 1;
    });
    const pnl = pnlMv - pnlCost;
    return {
      mv, cost, pnlMv, pnlCost, pnl, pnlCount, missingPrice, missingCost,
      hasPrice: mv > 0,
      pnlPct: pnlCost > 0 ? pnl / pnlCost : null,
      coverage,
    };
  }

  /**
   * 证据与缺口摘要（事实，无指令）：直接透传后端 review.summary；
   * 模块未运行时给出可读的降级文案。
   */
  function reviewSummary(review) {
    if (!review || !review.rule_version) {
      return "价值研判模块未运行：本快照无市场观察；本工具只陈述证据与缺口，不提供交易建议。";
    }
    return review.summary || "";
  }

  return {
    fmtPct,
    fmtPctOrNull,
    statusLabel,
    toneLabel,
    toneClass,
    researchModel,
    peSentence,
    spreadSentence,
    portfolioStats,
    reviewSummary,
  };
});
