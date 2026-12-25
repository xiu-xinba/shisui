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

  const GLOSSARY_ITEMS = Object.freeze([
    Object.freeze({
      id: "pe-percentile",
      short: "PE 分位",
      title: "PE 分位（市盈率历史分位）",
      keywords: "pe 市盈率 估值 分位 10年 样本",
      summary: "衡量当前指数市盈率（PE）在历史样本中所处的相对高低位置（0%–100%）。",
      howToRead: "拾穗采用近 10 个自然年窗口（至少 500 个有效样本，并列按「低于 + 0.5×等于」计）。分位偏低代表相对历史更便宜，偏高代表相对历史更贵；样本不足、同日冲突或旧缓存时只保留事实或标「未知」，不强行分档。",
      limits: "只反映「与自身历史比」，不能说明成分股盈利是否正在下滑；指数成分与行业结构变迁也会让历史中枢发生偏移。",
      where: "总览 · 市场证据、研判 · 估值锚、罗盘四问",
    }),
    Object.freeze({
      id: "erp",
      short: "ERP",
      title: "ERP（股权风险溢价 / 股债性价比）",
      keywords: "erp 股债 性价比 国债 收益率 10y",
      summary: "指数盈利收益率（1 / PE）减去 10 年期国债收益率的差值（百分点）。",
      howToRead: "衡量承担股市波动相对国债多获得的当期静态回报补偿。数值越高，静态估值补偿越厚；拾穗要求 PE 与 10Y 国债按同日或 ≤7 天共同日对齐，超出窗口直接标缺口。",
      limits: "基于静态盈利计算，未包含未来盈利增速或衰退风险；国债利率短期剧烈变动同样会显著改变 ERP 读数。",
      where: "研判 · 估值锚、罗盘四问",
    }),
    Object.freeze({
      id: "ma200",
      short: "MA200",
      title: "MA200（200 日均线与成分广度）",
      keywords: "ma200 均线 趋势 广度 沪深300 前复权",
      summary: "近 200 个交易日收盘价的算术平均值（约 10 个月），及成分股站上该均线的比例。",
      howToRead: "价格在 MA200 上方反映中长期趋势偏强，下方反映偏弱；沪深300 研究页统计成分股等权站上 MA200 的占比（需 ≥200 根前复权日线），用来观察行情广度是否分散。",
      limits: "均线属于滞后指标，在震荡市易反复穿越；不能单独替代估值判断，拾穗也不以均线输出交易指令。",
      where: "研判 · 沪深300研究、罗盘 · 趋势背景",
    }),
    Object.freeze({
      id: "premium-discount",
      short: "折溢价",
      title: "折溢价（ETF 场内价 vs 单位净值）",
      keywords: "折溢价 溢价 折价 etf nav 净值",
      summary: "ETF 二级市场收盘价相对基金单位净值（NAV）的偏离比例：（场内价 − 净值）/ 净值。",
      howToRead: "正值为溢价（场内比净值贵），负值为折价（场内比净值便宜）。拾穗只在同一合格交易日计算折溢价；净值滞后、停牌或异常极小值时会明确标「历史参考」或「缺失」。",
      limits: "常规宽基 ETF 依赖申赎套利保持小幅偏离；申购受限、跨市场休市或情绪过热时易出现高溢价，需留意溢价回落风险。",
      where: "持仓详情 · ETF 核验卡片",
    }),
    Object.freeze({
      id: "tracking-error",
      short: "跟踪误差",
      title: "跟踪误差（ETF 相对指数的年化偏离）",
      keywords: "跟踪误差 跟踪偏离 etf 指数 误差 年化",
      summary: "ETF 单位净值日收益率与所跟踪标的指数日收益率之差的年化波动率。",
      howToRead: "数值越小，表示 ETF 净值越贴合标的指数。拾穗仅在样本 ≥30 个相邻交易日且无分红干扰窗口时给出年化跟踪误差，否则明确列出缺口原因。",
      limits: "价格指数不含成分股分红，而 ETF 净值包含分红与费用，稳定偏离未必等于管理失误；样本过短时误差参考价值有限。",
      where: "持仓详情 · ETF 核验卡片",
    }),
    Object.freeze({
      id: "risk-budget",
      short: "风险预算",
      title: "风险预算（个人回撤与资金上限）",
      keywords: "风险预算 回撤 仓位 上限 纪律 决策日志",
      summary: "在投入前预先为单只标的或组合设定的最大可承受回撤与资金上限。",
      howToRead: "先明确余钱期限与最大可承受回撤，再规划分批节奏与单只上限；拾穗只提供情景整理与本地决策日志，具体比例完全由用户自主设定并独立承担。",
      limits: "风险预算是事前的纪律约束，不保证收益，也无法消除极端行情下的超预期流动性波动与回撤。",
      where: "罗盘 · 本地决策日志、研判 · 观察清单",
    }),
  ]);

  function filterGlossary(query) {
    const q = String(query ?? "").trim().toLowerCase();
    if (!q) return GLOSSARY_ITEMS.slice();
    return GLOSSARY_ITEMS.filter((item) => {
      const hay = `${item.short} ${item.title} ${item.keywords} ${item.summary} ${item.howToRead} ${item.limits} ${item.where}`.toLowerCase();
      return hay.includes(q);
    });
  }

  /** 设置页分组导航元数据（3 组 × 2 项，无单条孤立组，无组名与项名重复，纯文字排版不含图标）。 */
  const SETTINGS_NAV_GROUPS = Object.freeze([
    Object.freeze({
      id: "preferences",
      label: "偏好与行为",
      items: Object.freeze([
        Object.freeze({ key: "appearance", label: "外观与显示", desc: "主题、界面密度、动效" }),
        Object.freeze({ key: "tray", label: "启动与托盘", desc: "关闭行为、开机托盘" }),
      ]),
    }),
    Object.freeze({
      id: "services",
      label: "服务与数据",
      items: Object.freeze([
        Object.freeze({ key: "ai", label: "AI 模型与额度", desc: "接口档案、模型、额度" }),
        Object.freeze({ key: "advisor", label: "Agent 引擎与画像", desc: "OpenCode、MCP 双调用、画像与风格" }),
        Object.freeze({ key: "data", label: "数据与本地库", desc: "缓存、Pack、数据健康" }),
      ]),
    }),
    Object.freeze({
      id: "system",
      label: "帮助与系统",
      items: Object.freeze([
        Object.freeze({ key: "keys", label: "快捷键与术语", desc: "快捷键速查、指标术语表" }),
        Object.freeze({ key: "about", label: "更新与关于", desc: "版本、签名更新、诊断" }),
      ]),
    }),
  ]);

  function settingsSectionMeta(key) {
    for (const group of SETTINGS_NAV_GROUPS) {
      const found = group.items.find((item) => item.key === key);
      if (found) return found;
    }
    return SETTINGS_NAV_GROUPS[0].items[0];
  }

  return {
    pageStatus,
    metricKind,
    metricNote,
    GLOSSARY_ITEMS,
    filterGlossary,
    SETTINGS_NAV_GROUPS,
    settingsSectionMeta,
  };
});
