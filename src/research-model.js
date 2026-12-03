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

  /* ---------- H3：缺失/过期证据契约（网页端展示映射） ----------
     后端逐项给出 missing/stale 标记与原因码；这里只做状态归并与原因码翻译，
     不复算任何市场结论。全局“部分数据为旧缓存”提示不参与单条证据判定。 */
  const EVIDENCE_REASON_LABELS = {
    TEMPERATURE_INPUT_MISSING: "温度输入缺失",
    TEMPERATURE_INPUT_STALE: "温度输入过期",
    PRICE_MISSING: "价格缺失",
    PRICE_STALE: "价格来自旧缓存",
    VOLUME_SERIES_EMPTY: "量能序列为空",
    VOLUME_STALE: "量能来自旧缓存",
    BREADTH_UNAVAILABLE: "涨跌家数不可用",
    BREADTH_STALE: "涨跌家数为旧日期",
    BREADTH_DATE_MISSING: "涨跌家数日期缺失",
    BREADTH_CORE_DATE_MISSING: "核心行情日缺失",
    BREADTH_DATE_MISMATCH: "涨跌家数日期不一致",
    pct_missing: "涨跌幅缺失",
    core_quote_stale: "核心报价来自旧缓存",
    amount_missing: "两市成交额所需指数报价缺失",
  };

  /** 原因码 → 原因码（中文说明）；后端没有中文时仍保留原码。 */
  function evidenceReasonLabel(code) {
    const raw = String(code ?? "").trim();
    return EVIDENCE_REASON_LABELS[raw] || "";
  }

  /** 展示用原因码：`A+B` 逐段翻译；未知码原样透出，不自造语义。 */
  function evidenceNote(code) {
    const raw = String(code ?? "").trim();
    if (!raw) return "";
    return raw
      .split("+")
      .map((part) => {
        const token = part.trim();
        if (!token) return "";
        const label = EVIDENCE_REASON_LABELS[token];
        return label ? `${token}（${label}）` : token;
      })
      .filter(Boolean)
      .join(" + ");
  }

  function evidenceStatus(missing, stale, reason, missingCode, staleCode) {
    if (missing === true) {
      return { unavailable: true, status: "missing", reason: reason || missingCode };
    }
    if (stale === true) {
      return { unavailable: true, status: "stale", reason: reason || staleCode };
    }
    return { unavailable: false, status: "available", reason: "" };
  }

  /** 总览/情绪共用的逐项证据状态；旧缓存缺省 false 仍按可用处理。 */
  function marketEvidence(market) {
    const m = market && typeof market === "object" ? market : {};
    return {
      temperature: evidenceStatus(
        m.temperature_missing === true,
        m.temperature_stale === true,
        m.temperature_reason,
        "TEMPERATURE_INPUT_MISSING",
        "TEMPERATURE_INPUT_STALE"
      ),
      volume: evidenceStatus(
        m.vol_missing === true,
        m.vol_stale === true,
        m.vol_reason,
        "VOLUME_SERIES_EMPTY",
        "VOLUME_STALE"
      ),
      breadth: evidenceStatus(
        m.breadth_missing === true,
        m.breadth_stale === true,
        m.breadth_reason,
        "BREADTH_UNAVAILABLE",
        "BREADTH_STALE"
      ),
      hs300Price: evidenceStatus(
        m.price_missing === true,
        m.price_stale === true,
        "",
        "PRICE_MISSING",
        "PRICE_STALE"
      ),
      hs300Pct: evidenceStatus(
        m.pct_missing === true,
        m.core_quote_stale === true,
        "",
        "pct_missing",
        "core_quote_stale"
      ),
      amount: evidenceStatus(m.amount_missing === true, false, "", "amount_missing", ""),
    };
  }

  /**
   * 组合统计（纯算术）：市值/成本/浮盈各自覆盖有效字段；缺成本不当 0 成本。
   * 现价/市值统一使用后端共享报价（v.quote.price）；技术观察只用于覆盖率，
   * 不再用技术尾价充当现价，也不产生评分或均分。
   */
  function portfolioStats(rows, signals) {
    // A3：使用端版本校验——只统计当前 rows 里存在的代码，已删除持仓的
    // 迟到信号不得计入覆盖或合计。
    const codes = new Set((rows || []).map((r) => String(r.code).trim()));
    const price = {};
    (signals || []).forEach((v) => {
      if (!codes.has(String(v.holding.code).trim())) return;
      if (v.quote && Number(v.quote.price) > 0) {
        price[String(v.holding.code).trim()] = Number(v.quote.price);
      }
    });
    let mv = 0;
    let cost = 0;
    let pnlMv = 0;
    let pnlCost = 0;
    let pnlCount = 0;
    let missingPrice = 0;
    let missingCost = 0;
    let costNotUsable = 0;
    const coverage = { total: 0, observed: 0, strong: 0, weak: 0, neutral: 0 };
    (rows || []).forEach((r) => {
      const shares = Number(r.shares) || 0;
      const p = price[String(r.code).trim()];
      const hasPrice = shares > 0 && Number(p) > 0;
      const rawCost = Number(r.cost);
      const costKnown = r.cost !== null && r.cost !== undefined && String(r.cost).trim() !== "" && Number.isFinite(rawCost);
      const hasUsableCost = shares > 0 && costKnown && rawCost > 0;
      if (hasPrice) mv += shares * p;
      else if (shares > 0) missingPrice += 1;
      if (costKnown) cost += shares * rawCost;
      else if (shares > 0) missingCost += 1;
      if (shares > 0 && costKnown && rawCost <= 0) costNotUsable += 1;
      if (hasPrice && hasUsableCost) {
        pnlMv += shares * p;
        pnlCost += shares * Number(r.cost);
        pnlCount += 1;
      }
    });
    (signals || []).forEach((v) => {
      if (!v || !v.tech) return;
      // A3：已删除持仓的迟到信号不计入覆盖。
      if (!codes.has(String(v.holding.code).trim())) return;
      coverage.total += 1;
      coverage.observed += 1;
      if (v.tech.tone === "strong") coverage.strong += 1;
      else if (v.tech.tone === "weak") coverage.weak += 1;
      else coverage.neutral += 1;
    });
    const pnl = pnlMv - pnlCost;
    return {
      mv, cost, pnlMv, pnlCost, pnl, pnlCount, missingPrice, missingCost, costNotUsable,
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

  /**
   * A3：有效信号入口。只有 signalsRev === holdingsRev 的快照可用于任何
   * 现行持仓结论（总览/列表/详情/图表/汇总/模板/AI 请求）。
   * 返回 { signals, stale }；stale=true 时 signals 必为空数组。
   */
  function effectiveSignals(signals, signalsRev, holdingsRev) {
    const stale = Number(signalsRev) !== Number(holdingsRev);
    return { signals: stale ? [] : (Array.isArray(signals) ? signals : []), stale };
  }

  /* ---------- P1.7b：Pack 状态 / 数据健康（纯展示映射，无 DOM） ---------- */

  const DATA_MODE_LABELS = {
    online: "在线",
    mixed: "在线 + 本地",
    // offline 可能是本地 Pack，也可能只是当日/历史缓存（后端 data_mode_from
    // 把 cache 与 pack 都算作本地）；标签不替后端断言来源，Pack 细节由
    // 「本地 Pack <id>（as_of …）」附加部分展示。
    offline: "离线（本地数据）",
    unavailable: "不可用",
  };

  const ORIGIN_LABELS = {
    online: "在线",
    cache: "缓存",
    pack: "本地 Pack",
  };

  /** data_mode 原样透出；未知码不改写，也不把本地 Pack 冒充在线。 */
  function dataModeLabel(mode) {
    const raw = String(mode ?? "").trim();
    return DATA_MODE_LABELS[raw] || raw || "未知";
  }

  /** origin 原样透出；未知码不改写，也不自造语义。 */
  function originLabel(origin) {
    const raw = String(origin ?? "").trim();
    return ORIGIN_LABELS[raw] || raw || "未知";
  }

  function isPackValid(status) {
    return status?.initialized === true && status?.current_valid === true;
  }

  function isPackInvalid(status) {
    return status?.initialized === true && status?.current_valid !== true;
  }

  function isPackMissing(status) {
    return status?.initialized !== true;
  }

  /**
   * Pack 状态区展示模型：只按后端字段归并；不初始化时不编造 rows/files。
   * 返回 { initialized, valid, invalid, headline, tone, error, fields, gaps }。
   */
  function packStatusView(status) {
    const valid = isPackValid(status);
    const invalid = isPackInvalid(status);
    const missing = isPackMissing(status);
    const error = status && typeof status.error === "string" ? status.error : "";
    const fields = valid
      ? [
          { key: "pack_id", label: "Pack ID", value: status.pack_id || "—" },
          { key: "as_of", label: "数据截至", value: status.as_of || "—" },
          { key: "created_at", label: "生成时间", value: status.created_at || "—" },
          { key: "rows", label: "数据行", value: String(status.rows ?? 0) },
          { key: "datasets", label: "数据集", value: Array.isArray(status.datasets) && status.datasets.length ? status.datasets.join("、") : "—" },
          { key: "files", label: "文件", value: String(status.files ?? 0) },
          { key: "gaps", label: "缺口", value: Array.isArray(status.gaps) && status.gaps.length ? `${status.gaps.length} 项` : "无" },
        ]
      : [];
    return {
      initialized: status?.initialized === true,
      valid,
      invalid,
      missing,
      headline: valid ? "本地 Pack 可用" : invalid ? "本地 Pack 校验失败" : "本地 Pack 未初始化",
      tone: valid ? "ok" : invalid ? "err" : "dim",
      error,
      fields,
      gaps: valid && Array.isArray(status?.gaps) ? status.gaps : [],
    };
  }

  /**
   * 数据健康展示模型：直接透传 data_mode / pack_id / pack_as_of / sources / gaps。
   * 不把 offline 冒充 online；mixed 由逐来源 origin 呈现。
   */
  function packHealthView(health) {
    const mode = String(health?.data_mode ?? "").trim();
    const sources = Array.isArray(health?.sources) ? health.sources : [];
    return {
      mode,
      modeLabel: dataModeLabel(mode),
      packId: health?.pack_id ?? null,
      packAsOf: health?.pack_as_of ?? null,
      sources: sources.map((s) => ({
        key: String(s?.key ?? ""),
        label: String(s?.label ?? s?.key ?? ""),
        status: String(s?.status ?? ""),
        origin: String(s?.origin ?? ""),
        originLabel: originLabel(s?.origin),
        dataDate: String(s?.data_date ?? ""),
        reason: String(s?.reason ?? ""),
      })),
      gaps: Array.isArray(health?.gaps) ? health.gaps : [],
    };
  }

  /**
   * A3：AI 解读请求体由生产函数构造（Node 可测）。
   * 只包含结构化证据与缺口；holdings 只含当前 rows 中存在的技术观察——
   * signals 里的迟到/已删代码条目一律不得进入请求（rows 为权威来源）。
   * revs 可选：{ signalsRev, holdingsRev }；不一致时返回 blocked，不构造 payload。
   * 返回 { prompt, payload } 或 { blocked: true, reason }。
   */
  function buildAiPrompt(market, signals, rows, revs) {
    if (revs && Number(revs.signalsRev) !== Number(revs.holdingsRev)) {
      return { blocked: true, reason: "STALE_SIGNALS", prompt: "", payload: null };
    }
    const review = market && market.review && market.review.rule_version ? market.review : null;
    const codes = new Set((rows || []).map((r) => String(r.code).trim()));
    const holdings = (signals || [])
      .filter((v) => v.tech && codes.has(String(v.holding.code).trim()))
      .map((v) => ({
        code: v.holding.code,
        name: v.tech.name,
        tone: v.tech.tone,
        metrics: v.tech.metrics,
        observations: v.tech.observations,
      }));
    const marketOut = review
      ? {
          rule_version: review.rule_version,
          eval_date: review.eval_date,
          pe: review.pe,
          dividend_spread: review.dividend_spread,
          earnings_spread: review.earnings_spread,
          observations: review.market,
          conflicts: review.conflicts,
        }
      : { note: "价值研判模块未运行，本快照无市场观察" };
    const fw = "研判基准（李大霄《投资战略（第三版）》页 5-12/26-28/37-38/57-66/136-148/171-172/197-204/252-257；巴菲特 1986/1992/1996/2007/2013 股东信与《所有者手册》）：估值锚、情绪与量能（反向指标）、结构分化、供求与政策、杠杆水位、风向标；能力圈与长期持有。\n" +
      "你的任务：只解释下面 JSON 里的结构化证据与缺口（状态/原因码/截至日期），指出证据之间是否一致或冲突；证据不足时明确说「证据不足」。\n" +
      "禁止：新增规则或数据、输出加减仓建议、仓位百分比、买卖时点、预测点位；不要把技术观察当作估值证据。\n";
    const payload = { market: marketOut, holdings };
    return {
      prompt: fw + "结构化证据 JSON：\n" + JSON.stringify(payload, null, 2),
      payload,
    };
  }

  return {
    fmtPct,
    fmtPctOrNull,
    effectiveSignals,
    buildAiPrompt,
    statusLabel,
    toneLabel,
    toneClass,
    researchModel,
    peSentence,
    spreadSentence,
    portfolioStats,
    reviewSummary,
    evidenceReasonLabel,
    evidenceNote,
    marketEvidence,
    dataModeLabel,
    originLabel,
    packStatusView,
    packHealthView,
  };
});
