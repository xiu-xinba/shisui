/* 研判/组合领域模型：纯函数、无 DOM、无全局 state。浏览器挂 window.ShisuiResearchModel，Node 下 module.exports。 */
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

  function cooldownVerdict(temp, vol, valuationLow) {
    const lead = `情绪与量能已到冰点（温度 ${temp.toFixed(1)}、量能分位 ${(vol * 100).toFixed(0)}%），`;
    const tail = "——这是“冷却观察区”，不等于“钻石底”。按书：不恐慌割肉，也不豪赌抄底；只在最低估最优质的核心资产上分批。";
    if (valuationLow === true) return `${lead}估值也处于历史低位，但风向标与杠杆待确认${tail}`;
    if (valuationLow === false) return `${lead}但估值尚未到历史低位、风向标与杠杆待确认${tail}`;
    return `${lead}但估值数据暂不可用，风向标与杠杆待确认${tail}`;
  }

  function researchModel(market) {
    const m = market;
    if (!m) return null;
    const vmap = {};
    (m.valuations || []).forEach((v) => { vmap[v.name] = v; });
    const hs300v = vmap["沪深300"] || null;
    const zz500v = vmap["中证500"] || null;
    const cyb50v = vmap["创业板50"] || null;
    const hs300p = hs300v ? hs300v.pct : null;
    const zz500p = zz500v ? zz500v.pct : null;
    const cyb50p = cyb50v ? cyb50v.pct : null;
    const temp = m.temperature;
    const vol = m.vol_pct;
    const spread = m.spread20 ?? null;
    const peRows = m.pe_rows || [];
    const peOf = (n) => peRows.find((r) => r.name === n) || null;
    const hsPe = peOf("沪深300");
    const zzPe = peOf("中证500");
    const sz50Pe = peOf("上证50");
    const hsPePct = hsPe ? hsPe.pct : null;
    const erp = m.erp || null;
    const bond10 = m.bond10;
    const bondAsOf = m.bond_as_of || null;
    const margin = m.margin || null;
    const div = m.dividend || null;
    const etfVol = m.etf_vol_pct;
    const hsCloses = (m.idx_points || []).map((p) => p.close);
    const hsRet60 = hsCloses.length > 61
      ? hsCloses[hsCloses.length - 1] / hsCloses[hsCloses.length - 61] - 1
      : null;

    const bottomValuationOk = hsPePct !== null ? hsPePct < 0.3 : null;
    // PE 缺失时点位分位只作参考信息，绝不能冒充「PE 条件通过」。
    const bottomValuationDetail = hsPe
      ? `PE ${hsPe.pe.toFixed(1)} · ${(hsPe.pct * 100).toFixed(0)}% 分位`
      : hs300p !== null
        ? `PE 不可用；点位 ${(hs300p * 100).toFixed(0)}%（仅参考，不计入）`
        : "估值数据不可用";
    const zzPePct = zzPe ? zzPe.pct : null;
    const topPeOk = (hsPePct !== null || zzPePct !== null)
      ? ((hsPePct !== null && hsPePct > 0.7) || (zzPePct !== null && zzPePct > 0.7))
      : null;
    // 顶部估值条件同样只看 PE；点位分位只作参考，不作兜底判定。
    const topValuationOk = topPeOk;
    const topValuationDetail = topPeOk !== null
      ? `沪深300 ${hsPe ? (hsPe.pct * 100).toFixed(0) + "%" : "—"} · 中证500 ${zzPe ? (zzPe.pct * 100).toFixed(0) + "%" : "—"}`
      : (hs300p !== null || zz500p !== null)
        ? `PE 不可用；点位 ${hs300p !== null ? (hs300p * 100).toFixed(0) + "%" : "—"} / ${zz500p !== null ? (zz500p * 100).toFixed(0) + "%" : "—"}（仅参考，不计入）`
        : "估值数据不可用";
    const bottomConds = [
      {
        t: "主要宽基估值处于低位区（沪深300 PE 分位<30%）",
        ok: bottomValuationOk,
        detail: bottomValuationDetail,
      },
      { t: "情绪到达冰点（温度<30）", ok: temp < 30, detail: `当前 ${temp.toFixed(1)}` },
      { t: "量能地量（分位<30%）", ok: vol < 0.3, detail: `当前 ${(vol * 100).toFixed(0)}%` },
      { t: "核心资产结构性抗跌（20日收益差>2%）", ok: spread === null ? null : spread > 0.02, detail: spread === null ? "数据不可用" : `当前 ${(spread * 100).toFixed(1)}%` },
      { t: "政策友好", ok: null, detail: "需人工跟踪" },
      { t: "风向标出手（汇金/社保/ETF/外资）", ok: null, detail: "需人工跟踪" },
      { t: "杠杆出清", ok: null, detail: "需人工跟踪" },
    ];
    const topConds = [
      {
        t: "估值整体高位（沪深300或中证500 PE 分位>70%）",
        ok: topValuationOk,
        detail: topValuationDetail,
      },
      { t: "情绪过热（温度>70）", ok: temp > 70, detail: `当前 ${temp.toFixed(1)}` },
      { t: "放量滞涨（量能>70% 且指数下跌）", ok: vol > 0.7 && m.last_pct < 0, detail: `量能 ${(vol * 100).toFixed(0)}% · 沪深300 ${fmtPct(m.last_pct)}` },
      { t: "亢奋段（近60日涨幅>15%）", ok: hsRet60 !== null && hsRet60 > 0.15, detail: hsRet60 !== null ? `当前 ${fmtPct(hsRet60)}` : "需60日数据" },
      { t: "产业资本减持 / 政策收紧 / 加杠杆", ok: null, detail: "需人工跟踪" },
      { t: "供给放量（IPO/解禁加速）", ok: null, detail: "需人工跟踪" },
    ];
    const bOk = bottomConds.filter((c) => c.ok === true).length;
    const tOk = topConds.filter((c) => c.ok === true).length;

    let badge, badgeTone, verdict;
    if (tOk >= 2) {
      badge = "过热预警"; badgeTone = "red";
      verdict = "顶部条件正在累积：估值偏高与情绪/量能过热若同时出现，应主动降低仓位弹性、远离高估品种。按书：顶部是“卖”的问题，不是“选”的问题。";
    } else if (temp < 30 && vol < 0.3) {
      badge = "冷却 · 观察区"; badgeTone = "teal";
      verdict = cooldownVerdict(temp, vol, bottomValuationOk);
    } else if (spread !== null && spread > 0.02) {
      badge = "结构市 · 核心资产占优"; badgeTone = "blue";
      verdict = "指数分化明显：核心资产相对抗跌、高估品种继续出清。这正是书中“好股票的牛市、差股票的出清市”的现实版本——答案不在指数点位，而在持有什么。";
    } else {
      badge = "中性 · 结构市"; badgeTone = "hold";
      // 估值不可用时不得断言「整体估值中性」（A8）。
      verdict = hsPePct === null
        ? "情绪与量能常态，未出现系统性机会或风险信号；但 PE 数据暂不可用，无法确认估值水平。按书：维持结构、等待信号，不追高、不豪赌。"
        : "整体估值中性、情绪与量能常态，未出现系统性机会或风险信号。按书：维持结构、等待信号，不追高、不豪赌。";
    }

    return {
      m, hs300v, zz500v, cyb50v, hs300p, zz500p, cyb50p, temp, vol, spread,
      hsPe, zzPe, sz50Pe, hsPePct, zzPePct, erp, bond10, bondAsOf, margin, div, etfVol, hsRet60,
      bottomConds, topConds, bOk, tOk, badge, badgeTone, verdict,
    };
  }

  /* 市值/成本各自覆盖有效字段；浮动盈亏只累计价格与成本同时具备的持仓，避免缺成本被当成 0 成本。 */
  function portfolioStats(rows, signals) {
    const price = {};
    (signals || []).forEach((v) => {
      if (v.signal && v.signal.metrics.last_close > 0) {
        price[v.holding.code.trim()] = v.signal.metrics.last_close;
      }
    });
    let mv = 0;
    let cost = 0;
    let pnlMv = 0;
    let pnlCost = 0;
    let pnlCount = 0;
    let missingPrice = 0;
    let missingCost = 0;
    let scoreSum = 0;
    let scoreN = 0;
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
      const sig = (signals || []).find((v) => v.holding.code.trim() === String(r.code).trim() && v.signal);
      if (sig) { scoreSum += sig.signal.score; scoreN++; }
    });
    const pnl = pnlMv - pnlCost;
    return {
      mv, cost, pnlMv, pnlCost, pnl, pnlCount, missingPrice, missingCost,
      hasPrice: mv > 0,
      pnlPct: pnlCost > 0 ? pnl / pnlCost : null,
      avg: scoreN ? Math.round(scoreSum / scoreN) : null,
      scoreN,
    };
  }

  function positionReference(avgScore, temperature) {
    if (avgScore === null || avgScore === undefined) {
      return "暂无可计算信号，维持现有仓位结构";
    }
    const base = avgScore >= 2
      ? "信号整体偏多，可考虑小幅上调风险仓位（如 +5%~15%）"
      : avgScore <= -2
        ? "信号整体偏空，可考虑小幅下调风险仓位（如 -5%~15%）"
        : "信号整体中性，建议维持现有仓位结构";
    if (temperature > 70) return base + "；当前市场偏过热，避免追高，分批操作";
    if (temperature < 30) return base + "；当前市场偏冷却，分批布局、留足现金";
    return base;
  }

  return { fmtPct, cooldownVerdict, researchModel, portfolioStats, positionReference };
});
