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
    if (v == null || !Number.isFinite(Number(v))) return "—";
    const n = Number(v);
    return `${n >= 0 ? "+" : ""}${(n * 100).toFixed(2)}%`;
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
    let costCount = 0;
    let pnlMv = 0;
    let pnlCost = 0;
    let pnlCount = 0;
    let missingPrice = 0;
    let missingCost = 0;
    let costNotUsable = 0;
    const coverage = { total: 0, observed: 0, strong: 0, weak: 0, neutral: 0 };
    (rows || []).forEach((r) => {
      const rawShares = Number(r.shares);
      const shares = r.shares !== null && r.shares !== undefined && typeof r.shares !== "boolean" &&
        String(r.shares).trim() !== "" && Number.isFinite(rawShares) && rawShares > 0
        ? rawShares
        : 0;
      const p = price[String(r.code).trim()];
      const hasPrice = shares > 0 && Number(p) > 0;
      const rawCost = Number(r.cost);
      const costKnown = r.cost !== null && r.cost !== undefined && typeof r.cost !== "boolean" &&
        String(r.cost).trim() !== "" && Number.isFinite(rawCost);
      // 有效摊薄负成本（cost !== 0 && Number.isFinite(cost)）计入成本基数与绝对浮盈；
      // 仅零成本（cost === 0）不可用于收益率分母且归入 costNotUsable。
      const hasUsableCost = shares > 0 && costKnown && rawCost !== 0;
      if (hasPrice) mv += shares * p;
      else if (shares > 0) missingPrice += 1;
      if (hasUsableCost) {
        cost += shares * rawCost;
        costCount += 1;
      } else if (shares > 0) {
        if (costKnown) costNotUsable += 1;
        else missingCost += 1;
      }
      if (hasPrice && hasUsableCost) {
        pnlMv += shares * p;
        pnlCost += shares * rawCost;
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
      mv, cost, costCount, pnlMv, pnlCost, pnl, pnlCount, missingPrice, missingCost, costNotUsable,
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
    sqlite: "本地库（降级）",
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
    const dbDatasets = Array.isArray(health?.db_datasets) ? health.db_datasets : [];
    const raw = health?.raw_archive && typeof health.raw_archive === "object" ? health.raw_archive : null;
    const conflicts = health?.conflicts && typeof health.conflicts === "object" ? health.conflicts : null;
    const qualityFailures = Array.isArray(health?.quality_failures) ? health.quality_failures : [];
    const pit = health?.pit_summary && typeof health.pit_summary === "object" ? health.pit_summary : null;
    const etl = health?.etl_status && typeof health.etl_status === "object" ? health.etl_status : null;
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
      dbDatasets: dbDatasets.map((d) => ({
        dataset: String(d?.dataset ?? ""),
        label: String(d?.label ?? d?.dataset ?? ""),
        activeSource: String(d?.active_source ?? "—"),
        latestDate: d?.latest_date ? String(d.latest_date) : null,
        degraded: d?.degraded === true,
        consecutiveFailures: Number(d?.consecutive_failures) || 0,
        lastError: d?.last_error ? String(d.last_error) : null,
        circuitOpen: d?.circuit_open === true,
      })),
      rawArchive: raw
        ? {
            exists: raw.exists === true,
            filePairs: Number(raw.file_pairs) || 0,
            orphanBins: Number(raw.orphan_bins) || 0,
            orphanMetas: Number(raw.orphan_metas) || 0,
            totalBytes: Number(raw.total_bytes) || 0,
            sourcesCount: Number(raw.sources_count) || 0,
            datasetsCount: Number(raw.datasets_count) || 0,
            earliestDate: raw.earliest_date ? String(raw.earliest_date) : null,
            latestDate: raw.latest_date ? String(raw.latest_date) : null,
          }
        : null,
      conflicts: conflicts
        ? {
            count: Number(conflicts.count) || 0,
            ledgerError: conflicts.ledger_error ? String(conflicts.ledger_error) : null,
            recent: Array.isArray(conflicts.recent)
              ? conflicts.recent.map((c) => ({
                  recordedAt: String(c?.recorded_at ?? ""),
                  dataset: String(c?.dataset ?? ""),
                  symbol: String(c?.symbol ?? ""),
                  date: String(c?.date ?? ""),
                  field: String(c?.field ?? ""),
                  reasonCode: String(c?.reason_code ?? ""),
                  maxDiff: Number.isFinite(Number(c?.max_diff)) ? Number(c.max_diff) : null,
                  chosenSource: c?.chosen_source ? String(c.chosen_source) : null,
                }))
              : [],
          }
        : null,
      qualityFailures: qualityFailures.map((q) => ({
        scope: String(q?.scope ?? ""),
        target: String(q?.target ?? ""),
        reasonCode: String(q?.reason_code ?? ""),
        detail: String(q?.detail ?? ""),
      })),
      pitSummary: pit
        ? {
            verifiedCount: Number(pit.verified_count) || 0,
            partialCount: Number(pit.partial_count) || 0,
            unverifiedCount: Number(pit.unverified_count) || 0,
            entries: Array.isArray(pit.entries)
              ? pit.entries.map((e) => ({
                  dataset: String(e?.dataset ?? ""),
                  label: String(e?.label ?? e?.dataset ?? ""),
                  coverage: String(e?.coverage ?? "unverified"),
                  publishedField: e?.published_field ? String(e.published_field) : null,
                  coverageStart: e?.coverage_start ? String(e.coverage_start) : null,
                  reasonCode: String(e?.reason_code ?? ""),
                  note: String(e?.note ?? ""),
                }))
              : [],
          }
        : null,
      etlStatus: etl
        ? {
            ok: etl.ok === true,
            dryRun: etl.dry_run === true,
            executed: etl.executed === true,
            evalDate: String(etl.eval_date ?? ""),
            targetTradeDay: String(etl.target_trade_day ?? ""),
            gateStatus: String(etl.gate_status ?? ""),
            generatedAt: String(etl.generated_at ?? ""),
            dueCount: Number(etl.due_count) || 0,
            skippedCount: Number(etl.skipped_count) || 0,
            failedCount: Number(etl.failed_count) || 0,
          }
        : null,
      gaps: Array.isArray(health?.gaps) ? health.gaps : [],
    };
  }

  /* ---------- 1.4.0c：ETF 决策罗盘（只读证据展示，不产出策略结论） ---------- */

  const COMPASS_METRIC_LABELS = {
    index_close_price: "指数收盘价",
    index_total_return: "指数总收益",
    index_adjusted_price: "指数复权价",
    index_pe: "指数 PE",
    index_pb: "指数 PB",
    index_pb_percentile: "PB 分位",
    index_dividend_yield: "股息率",
    index_erp: "ERP",
    index_dy_spread: "股息率差",
    index_pe_percentile: "PE 分位",
    price_percentile: "价格分位",
    ma200: "MA200",
    macd_weekly: "周线 MACD 柱",
    macd_monthly: "月线 MACD 柱",
    volume_percentile: "量能分位",
    etf_fee: "ETF 综合费率",
    etf_scale: "ETF 规模",
    etf_liquidity_20d: "ETF 20 日成交额",
    etf_premium_discount: "ETF 折溢价",
    etf_tracking_error: "ETF 跟踪误差",
    index_weighted_roe: "指数加权 ROE",
    index_earnings_growth: "指数盈利增速",
    index_payout_ratio: "指数分红率",
    etf_shares_outstanding: "ETF 份额",
    etf_net_subscription: "ETF 净申购",
    market_pct_above_ma200: "全市场站上 MA200 比例",
    discipline_horizon: "期限",
    discipline_risk_budget: "风险预算",
    discipline_planned_batches: "计划批次",
    discipline_triggers: "触发条件",
    discipline_counterfactual: "反事实",
    discipline_review_date: "复盘日期",
    margin_balance: "两融余额",
    margin_pct_float: "两融占流通市值",
    ah_premium: "AH 股溢价",
    valuation_scissors: "估值剪刀差",
    advance_decline: "涨跌家数",
  };

  const COMPASS_REASON_LABELS = {
    NO_VERIFIED_ETF: "没有已核验候选 ETF",
    ETF_SCALE_AND_TURNOVER_MISSING: "规模与 20 日成交额均缺失",
    NO_TOTAL_RETURN_SERIES: "无总收益序列",
    NO_ADJUSTED_PRICE_SERIES: "无复权价格序列",
    NO_ETF_ADJUSTED_SERIES: "无 ETF 复权序列",
    NO_ETF_TOTAL_RETURN_SERIES: "无 ETF 总收益序列",
    NO_FEE_TAX_EXECUTION_MODEL: "无费用/税费/执行模型",
    NO_PE_SOURCE: "无 PE 数据源",
    NO_PB_SERIES: "无 PB 序列",
    NO_DIVIDEND_SOURCE: "无股息数据源",
    NO_ETF_AMOUNT_HISTORY: "无 ETF 成交额历史",
    NO_ETF_SHARE_SERIES: "无 ETF 份额序列",
    NO_ETF_FLOW_SERIES: "无 ETF 净申购序列",
    NO_ETF_MARGIN_SERIES: "无 ETF 两融序列",
    NO_CONSTITUENT_BREADTH: "无成份股宽度数据",
    NO_FUNDAMENTAL_WEIGHTS: "无成份股权重/财务数据",
    NO_FUNDAMENTAL_SERIES: "无成份股财务序列",
    NO_DIVIDEND_PAYOUT_SERIES: "无分红率序列",
    HISTORY_UNDER_10Y: "历史不足 10 年",
    INSUFFICIENT_COMPLETED_BARS: "已完成 bar 不足",
    INSUFFICIENT_PRICE_POINTS: "价格样本不足",
    // 1.4.0.2/S2 起后端新增的原因码：未知码仍原样透出，不自造语义。
    PE_VALUE_CONFLICT: "PE 同日数值冲突",
    PE_LATEST_INVALID: "最新 PE 数值无效",
    PE_STALE: "PE 数据过期",
    NO_COMMON_DATE: "无共同日期",
    FEATURE_BAR_INCOMPLETE: "未完成 bar（周期未收满）",
    HISTORICAL_AVAILABILITY_UNVERIFIED: "历史可得性未核验",
    HISTORICAL_SERIES_INCOMPLETE: "历史序列未覆盖评估日",
    INDEX_PRICE_NO_ADJUSTMENT: "指数点位无复权（不适用）",
    NOT_PROVIDED: "未提供",
    INVALID_VALUE: "数值无效",
    SAMPLE_INSUFFICIENT: "样本不足",
    FEATURE_NOT_IN_MATRIX: "不在矩阵内",
    FEATURE_NOT_READY: "数据未就绪",
    FEATURE_AS_OF_FUTURE: "数据日期晚于评估日",
    DISCIPLINE_INCOMPLETE: "纪律字段未填写",
    OOS_SAMPLE_INSUFFICIENT: "样本外观测不足",
    FORWARD_WINDOW_INCOMPLETE: "前向窗口未完成",
    PRICE_DATE_MISSING: "价格日期缺失",
    INPUT_NOT_SORTED: "输入未排序",
    INDEX_MISMATCH: "指数不匹配",
    ETF_PREMIUM_NOT_ASSEMBLED: "折溢价未装配",
    ETF_TRACKING_NOT_ASSEMBLED: "跟踪误差未装配",
    PRICE_ONLY_UNADJUSTED_NO_DIVIDENDS: "仅未复权价格、不含分红",
    TOTAL_RETURN_SERIES_MISSING: "总收益序列缺失",
    ETF_FEES_MISSING: "ETF 费用缺失",
    TRACKING_AND_PREMIUM_MISSING: "跟踪误差与折溢价缺失",
    TAXES_AND_SLIPPAGE_MISSING: "税费与滑点缺失",
    DIVIDENDS_MISSING: "分红序列缺失",
    BULL_BEAR_REGIMES_NOT_TESTED: "牛熊分段未检验",
    NO_WALKFORWARD: "未生成 walk-forward 报告",
    DATA_WALKFORWARD_READ_FAILED: "报告读取失败",
    RULE_VERSION_MISMATCH: "规则版本不一致",
  };

  // 展示文案不含动作词（后端预注册 state id 不变，原 id 放 title）。
  // 估值/趋势的 EvidenceInsufficient 序列化为 insufficient_evidence，
  // 质量的是 evidence_insufficient——两个 id 都映射成「证据不足」。
  const COMPASS_STATE_LABELS = {
    deep_undervalued: "深度低估",
    undervalued: "低估",
    fair: "合理",
    overvalued: "高估",
    overvalued_high_volume: "高估·高位放量波动",
    insufficient_data: "证据不足",
    undervalued_unconfirmed: "估值偏低·趋势未确认",
    undervalued_confirmed: "估值偏低·趋势已确认",
    fair_hold: "估值居中",
    overvalued_tighten: "估值偏高",
    insufficient_evidence: "证据不足",
    evidence_insufficient: "证据不足",
    uptrend: "上行",
    mixed: "混合",
    downtrend: "下行",
  };

  /** 指标名/原因码/状态：原样透出未知码，不自造含义。 */
  function compassMetricLabel(metric) {
    const raw = String(metric ?? "").trim();
    return COMPASS_METRIC_LABELS[raw] || raw || "—";
  }
  function compassReasonLabel(code) {
    const raw = String(code ?? "").trim();
    return COMPASS_REASON_LABELS[raw] || raw;
  }
  function compassStateLabel(state) {
    const raw = String(state ?? "").trim();
    return COMPASS_STATE_LABELS[raw] || raw || "未知";
  }

  /**
   * 状态 chip 视图：统一中性（chip-dim），不以颜色表达估值/趋势的好坏；
   * 原 state id 放 title。趋势方向如需配色，必须沿用研判页约定
   * （toneClass：上=红、下=绿），不得另立语义。
   */
  function compassStateChip(state) {
    const id = String(state ?? "").trim();
    return { id, label: compassStateLabel(id), tone: "chip-dim" };
  }

  function compassPct01(v, digits = 1) {
    return Number.isFinite(v) ? `${(v * 100).toFixed(digits)}%` : "—";
  }
  function compassFixed(v, digits = 2) {
    return Number.isFinite(v) ? v.toFixed(digits) : "—";
  }

  /** 从 `KLINE_INCOMPLETE: target=… latest=… [tag]` 提取 target/latest（无则空串）。 */
  function klineReasonDetail(reason) {
    const match = /target=([^\s]+)\s+latest=([^\s]+)/.exec(String(reason ?? ""));
    return match ? `target ${match[1]} · latest ${match[2]}` : "";
  }

  /**
   * 数据来源行的缓存/失败说明（页面负责转义）。
   * KLINE_INCOMPLETE 表示主源日线不完整、退到备源/缓存：不能笼统标「回退缓存」，
   * 要说清主源不完整并透出 reason 里的 target/latest；真实旧日期缓存回退仍显示「回退缓存」。
   */
  function sourceNote(source) {
    const s = source || {};
    const reason = String(s.reason ?? "").trim();
    if (reason.startsWith("KLINE_INCOMPLETE")) {
      const detail = klineReasonDetail(reason);
      return `主源不完整/备源不足${detail ? `（${detail}）` : ""}`;
    }
    if (s.origin === "pack") return "";
    if (s.origin === "sqlite") {
      const dataDate = String(s.data_date ?? "").trim();
      return dataDate ? `本地库降级（截至 ${dataDate}）` : "本地库降级";
    }
    if (s.stale) return `回退缓存（抓取日 ${s.cache_date || "—"}）`;
    if (reason === "NO_VALID_DATE") return "源可用，日期未知";
    if (reason && reason !== "OK" && reason !== "CACHE_FALLBACK") return `失败/无数据：${reason}`;
    return "本次/当日缓存";
  }

  /** 四问卡头评估日后缀：与 as_of 相同只说明一次；不同则并列显示。 */
  function compassEvalSuffix(evalDate, asOf) {
    const evalRaw = String(evalDate ?? "").trim();
    if (!evalRaw) return "";
    return evalRaw === String(asOf ?? "").trim()
      ? "（评估日同数据日）"
      : ` · 评估日 ${evalRaw}`;
  }

  /**
   * AI 外发与本地生成的边界说明（研报工作台「生成研报」与 AI 解读共用）。
   * 只陈述发送范围与不发送的内容，不承诺任何收益或结论。
   */
  function aiOutboundNote() {
    return "发送范围：组合/个股快照含持仓代码/名称、共享报价、技术观察、导入财报的字段数值；不含成本、份额或报表原文件；本地确定性研报不联网。";
  }

  /**
   * 研报降级说明（研报工作台）。
   * 只有 mode=ai_degraded 且带 degradation_reason 才显示；旧 bundle 无该字段 / 空串 → 不显示，界面保持原样。
   * 降级不是阻断错误（validation_errors 可以为空），因此文案只陈述原因，不得写成「校验失败」。
   */
  function reportDegradationNote(report) {
    const r = report || {};
    if (String(r.mode ?? "") !== "ai_degraded") return "";
    const reason = String(r.degradation_reason ?? "").trim();
    return reason ? `降级原因：${reason}` : "";
  }

  function etfCandidateView(c) {
    return {
      code: String(c?.fund_code ?? ""),
      name: String(c?.fund_name ?? ""),
      scaleYi: Number.isFinite(c?.scale_yi) ? c.scale_yi : null,
      scaleAsOf: String(c?.scale_as_of ?? ""),
      feePct: Number.isFinite(c?.management_fee_pct) && Number.isFinite(c?.custody_fee_pct)
        ? c.management_fee_pct + c.custody_fee_pct
        : null,
      trackingError: Number.isFinite(c?.tracking_error_annualized) ? c.tracking_error_annualized : null,
      verifiedAt: String(c?.verified_at ?? ""),
      verified: c?.verified === true,
      sourceUrl: String(c?.source_url ?? ""),
      dividendNote: String(c?.dividend_note ?? ""),
    };
  }

  /** 就绪矩阵视图：六指数卡片 + 代表/备选 + 缺失/许可行；不补 0、不重排。 */
  function compassReadinessView(readiness) {
    const data = readiness || {};
    const rowsView = (row) => ({
      metric: String(row?.metric ?? ""),
      label: compassMetricLabel(row?.metric),
      group: String(row?.group ?? ""),
      availability: String(row?.availability ?? ""),
      pipeline: String(row?.pipeline ?? ""),
      missingReason: String(row?.missing_reason ?? ""),
      reasonLabel: compassReasonLabel(row?.missing_reason),
      license: String(row?.license ?? ""),
      licenseStatus: String(row?.license_status ?? ""),
      asOf: String(row?.as_of ?? ""),
      asOfBasis: String(row?.as_of_basis ?? ""),
      detail: String(row?.detail ?? ""),
    });
    const indices = (Array.isArray(data.indices) ? data.indices : []).map((index) => {
      const rows = (Array.isArray(index?.rows) ? index.rows : []).map(rowsView);
      const selection = index?.selection || {};
      return {
        code: String(index?.index_code ?? ""),
        name: String(index?.index_name ?? ""),
        quoteSymbol: String(index?.index_quote_symbol ?? ""),
        evidenceName: String(index?.evidence_index_name ?? ""),
        selection: {
          status: String(selection.status ?? ""),
          reason: String(selection.reason ?? ""),
          reasonLabel: compassReasonLabel(selection.reason),
          representative: selection.representative ? etfCandidateView(selection.representative) : null,
          alternatives: (Array.isArray(selection.alternatives) ? selection.alternatives : []).map(etfCandidateView),
          rankingRule: String(selection.ranking_rule ?? ""),
          detail: String(selection.detail ?? ""),
        },
        rows,
        // 缺失与不适用分开：not_applicable（如指数点位无复权）不是数据缺口，不并入「缺失」。
        missingRows: rows.filter((row) => row.availability !== "available" && row.availability !== "not_applicable"),
        naRows: rows.filter((row) => row.availability === "not_applicable"),
        unverifiedRows: rows.filter((row) => row.licenseStatus === "unverified"),
        gaps: rows.filter((row) => row.availability !== "available")
          .map((row) => `${row.metric}:${row.missingReason || "MISSING"}`),
      };
    });
    return {
      ruleVersion: String(data.rule_version ?? ""),
      evidenceSchema: String(data.evidence_schema ?? ""),
      evidenceCheckedAt: String(data.evidence_checked_at ?? ""),
      evidenceSource: String(data.evidence_source ?? ""),
      evidenceLicense: String(data.evidence_license ?? ""),
      indexCodeVerification: String(data.index_code_verification ?? ""),
      scaleAsOf: String(data.scale_as_of ?? ""),
      indices,
      unavailableMetrics: (Array.isArray(data.unavailable_metrics) ? data.unavailable_metrics : []).map((m) => ({
        metric: String(m?.metric ?? ""),
        label: compassMetricLabel(m?.metric),
        missingReason: String(m?.missing_reason ?? ""),
        reasonLabel: compassReasonLabel(m?.missing_reason),
        detail: String(m?.detail ?? ""),
      })),
      gaps: Array.isArray(data.gaps) ? data.gaps.map(String) : [],
      notes: Array.isArray(data.notes) ? data.notes.map(String) : [],
    };
  }

  function evidenceMissingView(list) {
    return (Array.isArray(list) ? list : []).map((m) => ({
      metric: String(m?.metric ?? ""),
      label: compassMetricLabel(m?.metric),
      reason: String(m?.reason ?? ""),
      reasonLabel: compassReasonLabel(m?.reason),
    }));
  }

  /** 四问视图：只透传证据/状态/缺口；conclusion_allowed 固定按后端值（当前恒 false）。 */
  function compassAssessmentView(resp) {
    const data = resp || {};
    const a = data.assessment || {};
    const pctView = (p) => (p && Number.isFinite(p.pct) ? { pct: p.pct, sample: Number(p.sample) || 0 } : null);
    const macdView = (m) => (m && Number.isFinite(m.hist) ? {
      dif: Number(m.dif), dea: Number(m.dea), hist: Number(m.hist), barsUsed: Number(m.bars_used) || 0,
    } : null);
    const valuation = a.valuation || {};
    const quality = a.quality || {};
    const trend = a.trend || {};
    const discipline = a.discipline || {};
    const product = a.product || {};
    const context = a.context || {};
    return {
      ruleVersion: String(data.rule_version ?? ""),
      indexCode: String(data.index_code ?? ""),
      indexName: String(data.index_name ?? ""),
      asOf: String(data.as_of ?? ""),
      // 评估截止日（S2 起后端返回；旧响应可能没有，渲染时只在存在时显示）。
      evalDate: String(data.eval_date ?? ""),
      priceBasis: String(data.price_basis ?? ""),
      representativeEtf: String(data.representative_etf ?? ""),
      conclusionAllowed: data.conclusion_allowed === true,
      stageConclusion: data.stage_conclusion ? String(data.stage_conclusion) : null,
      blockers: (Array.isArray(data.blockers) ? data.blockers : []).map((code) => ({
        code: String(code), label: compassReasonLabel(code),
      })),
      gaps: Array.isArray(data.gaps) ? data.gaps.map(String) : [],
      valuation: {
        state: String(valuation.state ?? ""),
        label: compassStateLabel(valuation.state),
        status: String(valuation.status ?? ""),
        asOf: String(valuation.as_of ?? ""),
        pe: Number.isFinite(valuation.pe) ? valuation.pe : null,
        pb: Number.isFinite(valuation.pb) ? valuation.pb : null,
        pbPercentile: pctView(valuation.pb_percentile),
        dividendYield: Number.isFinite(valuation.dividend_yield) ? valuation.dividend_yield : null,
        erp: Number.isFinite(valuation.erp) ? valuation.erp : null,
        dySpread: Number.isFinite(valuation.dy_spread) ? valuation.dy_spread : null,
        pePercentile: pctView(valuation.pe_percentile),
        pricePercentile: pctView(valuation.price_percentile),
        confirmation: typeof valuation.confirmation === "boolean" ? valuation.confirmation : null,
        confirmationDetail: String(valuation.confirmation_detail ?? ""),
        detail: String(valuation.detail ?? ""),
        missing: evidenceMissingView(valuation.missing),
      },
      quality: {
        state: String(quality.state ?? ""),
        status: String(quality.status ?? ""),
        asOf: String(quality.as_of ?? ""),
        items: (Array.isArray(quality.available) ? quality.available : []).map((q) => ({
          metric: String(q?.metric ?? ""),
          label: compassMetricLabel(q?.metric),
          value: Number(q?.value),
          asOf: String(q?.as_of ?? ""),
          source: String(q?.source ?? ""),
        })),
        impliedRoeProxy: quality.implied_roe_proxy && Number.isFinite(quality.implied_roe_proxy.value) ? {
          value: Number(quality.implied_roe_proxy.value),
          isProxy: quality.implied_roe_proxy.is_proxy === true,
          note: String(quality.implied_roe_proxy.note ?? ""),
        } : null,
        detail: String(quality.detail ?? ""),
        missing: evidenceMissingView(quality.missing),
      },
      trend: {
        state: String(trend.state ?? ""),
        label: compassStateLabel(trend.state),
        status: String(trend.status ?? ""),
        asOf: String(trend.as_of ?? ""),
        roleNote: String(trend.role_note ?? ""),
        stagnationWarning: trend.stagnation_warning ? String(trend.stagnation_warning) : null,
        ma200: trend.ma200 && Number.isFinite(trend.ma200.ma200) ? {
          close: Number(trend.ma200.close),
          ma200: Number(trend.ma200.ma200),
          samples: Number(trend.ma200.samples) || 0,
        } : null,
        ma200Position: String(trend.ma200_position ?? ""),
        macdWeekly: macdView(trend.macd_weekly),
        macdMonthly: macdView(trend.macd_monthly),
        volume: pctView(trend.volume_percentile),
        volumeBucket: String(trend.volume_bucket ?? ""),
        detail: String(trend.detail ?? ""),
        missing: evidenceMissingView(trend.missing),
      },
      discipline: {
        status: String(discipline.status ?? ""),
        asOf: String(discipline.as_of ?? ""),
        horizon: discipline.horizon ?? null,
        riskBudget: discipline.risk_budget ?? null,
        plannedBatches: Number.isInteger(discipline.planned_batches) ? discipline.planned_batches : null,
        triggers: Array.isArray(discipline.triggers) ? discipline.triggers.map(String) : [],
        counterfactual: discipline.counterfactual ?? null,
        reviewDate: discipline.review_date ?? null,
        missingFields: (Array.isArray(discipline.missing_fields) ? discipline.missing_fields : []).map(String),
        invalidFields: (Array.isArray(discipline.invalid_fields) ? discipline.invalid_fields : []).map(String),
        detail: String(discipline.detail ?? ""),
        missing: evidenceMissingView(discipline.missing),
      },
      product: {
        status: String(product.status ?? ""),
        asOf: String(product.as_of ?? ""),
        etfFee: Number.isFinite(product.etf_fee) ? product.etf_fee : null,
        etfScale: Number.isFinite(product.etf_scale) ? product.etf_scale : null,
        etfLiquidity: Number.isFinite(product.etf_liquidity) ? product.etf_liquidity : null,
        etfPremium: Number.isFinite(product.etf_premium) ? product.etf_premium : null,
        etfTrackingError: Number.isFinite(product.etf_tracking_error) ? product.etf_tracking_error : null,
        detail: String(product.detail ?? ""),
        missing: evidenceMissingView(product.missing),
      },
      context: {
        status: String(context.status ?? ""),
        asOf: String(context.as_of ?? ""),
        marginBalance: Number.isFinite(context.margin_balance) ? context.margin_balance : null,
        marginPctFloat: Number.isFinite(context.margin_pct_float) ? context.margin_pct_float : null,
        marginLevel: context.margin_level ? String(context.margin_level) : null,
        ahPremium: Number.isFinite(context.ah_premium) ? context.ah_premium : null,
        ahPremiumPct: Number.isFinite(context.ah_premium_pct) ? context.ah_premium_pct : null,
        valuationScissors: Number.isFinite(context.valuation_scissors) ? context.valuation_scissors : null,
        advanceDecline: Number.isFinite(context.advance_decline) ? context.advance_decline : null,
        detail: String(context.detail ?? ""),
        missing: evidenceMissingView(context.missing),
      },
      missing: evidenceMissingView(a.missing),
    };
  }

  /** Walk-forward 报告摘要视图：not_run / valid / invalid；invalid 只带 error_code。 */
  function compassWalkforwardView(summary) {
    const s = summary || {};
    return {
      status: String(s.status ?? ""),
      errorCode: s.error_code ? String(s.error_code) : null,
      errorLabel: s.error_code ? compassReasonLabel(s.error_code) : "",
      ruleVersion: s.rule_version ? String(s.rule_version) : null,
      generatedAt: s.generated_at ? String(s.generated_at) : null,
      priceBasis: s.price_basis ? String(s.price_basis) : null,
      conclusionAllowed: s.conclusion_allowed === true,
      stageConclusion: s.stage_conclusion ? String(s.stage_conclusion) : null,
      indexCount: Number.isInteger(s.index_count) ? s.index_count : 0,
      indices: (Array.isArray(s.indices) ? s.indices : []).map((w) => ({
        indexCode: String(w?.index_code ?? ""),
        indexName: String(w?.index_name ?? ""),
        historySource: String(w?.history_source ?? ""),
        representativeEtf: w?.representative_etf ? String(w.representative_etf) : null,
        points: Number.isInteger(w?.points) ? w.points : null,
        pePoints: Number.isInteger(w?.pe_points) ? w.pe_points : null,
        inputCount: Number.isInteger(w?.input_count) ? w.input_count : null,
        inputFirst: w?.input_first ? String(w.input_first) : null,
        inputLast: w?.input_last ? String(w.input_last) : null,
        latestPeAsOf: w?.latest_pe_as_of ? String(w.latest_pe_as_of) : null,
        latestDividendAsOf: w?.latest_dividend_as_of ? String(w.latest_dividend_as_of) : null,
        walkforwardStatus: w?.walkforward_status ? String(w.walkforward_status) : null,
        oosCount: Number.isInteger(w?.oos_count) ? w.oos_count : null,
        pricedOos: Number.isInteger(w?.priced_oos) ? w.priced_oos : null,
        states: (Array.isArray(w?.states) ? w.states : []).map((st) => ({
          state: String(st?.state ?? ""),
          label: compassStateLabel(st?.state),
          samples: Number.isInteger(st?.samples) ? st.samples : null,
          status: String(st?.status ?? ""),
        })),
        blockers: (Array.isArray(w?.blockers) ? w.blockers : []).map(String),
        gaps: (Array.isArray(w?.gaps) ? w.gaps : []).map(String),
      })),
      globalGaps: (Array.isArray(s.global_gaps) ? s.global_gaps : []).map(String),
      notes: (Array.isArray(s.notes) ? s.notes : []).map(String),
      detail: String(s.detail ?? ""),
    };
  }

  /**
   * 决策日志：纯规范化（去空白、批次数整数化）；不生成任何默认值。
   * 计划批次与保存前校验（compassPlannedBatchesIssue）同一判定：
   * 留空或不是正整数即 null，不会出现「校验放行却被丢弃」或「被拦下却被改写」。
   */
  function compassDecisionLogView(raw) {
    const r = raw || {};
    const text = (v) => String(v ?? "").trim();
    const batchesRaw = r.plannedBatches ?? r.planned_batches;
    const batchesText = text(batchesRaw);
    const plannedBatches = batchesText !== "" && compassPlannedBatchesIssue(batchesText) === ""
      ? Number(batchesText)
      : null;
    const view = {
      horizon: text(r.horizon),
      riskBudget: text(r.riskBudget ?? r.risk_budget),
      plannedBatches,
      triggers: text(r.triggers),
      counterfactual: text(r.counterfactual),
      reviewDate: text(r.reviewDate ?? r.review_date),
      savedAt: text(r.savedAt ?? r.saved_at),
    };
    view.empty = !view.horizon && !view.riskBudget && !view.plannedBatches
      && !view.triggers && !view.counterfactual && !view.reviewDate;
    return view;
  }

  /**
   * 计划批次校验：可留空；填写则必须是十进制写法的正整数
   * （"4"/"2.0" 通过，"0"/"2.5"/"abc"/"1e3" 拦下）。返回提示文案，合法时返回空串。
   * 保存前先校验，避免用户填的值被规范化静默丢弃或改写。
   */
  function compassPlannedBatchesIssue(raw) {
    const text = String(raw ?? "").trim();
    if (text === "") return "";
    const n = /^\d+(?:\.\d+)?$/.test(text) ? Number(text) : NaN;
    return Number.isInteger(n) && n > 0 ? "" : "计划批次需为正整数";
  }

  /**
   * 复盘日期解析为 UTC 日序号（严格校验日历合法性，拒绝 2026-02-31 等非法日期）。
   */
  function parseYmdDayNumber(raw) {
    const text = String(raw ?? "").trim();
    const m = /^(\d{4})-(\d{2})-(\d{2})$/.exec(text);
    if (!m) return null;
    const y = Number(m[1]);
    const mo = Number(m[2]);
    const d = Number(m[3]);
    const ms = Date.UTC(y, mo - 1, d);
    const dt = new Date(ms);
    if (dt.getUTCFullYear() !== y || dt.getUTCMonth() !== mo - 1 || dt.getUTCDate() !== d) {
      return null;
    }
    return Math.floor(ms / 86400000);
  }

  /**
   * A-06 决策日志复盘提醒（纯本地日期比对，不构成交易建议）：
   * - none：未填写复盘日期；
   * - invalid：日期格式或日历不合法；
   * - overdue / today：已到复盘日（due=true）；
   * - soon：7 天内到期；
   * - scheduled：7 天以上。
   */
  function compassReviewReminder(logOrDate, todayYmd) {
    const rawDate = typeof logOrDate === "string"
      ? logOrDate
      : (logOrDate?.reviewDate ?? logOrDate?.review_date ?? "");
    const reviewDate = String(rawDate ?? "").trim();
    if (!reviewDate) {
      return { kind: "none", due: false, daysDiff: null, reviewDate: "", short: "", label: "未设复盘日期" };
    }
    const targetDay = parseYmdDayNumber(reviewDate);
    if (targetDay == null) {
      return { kind: "invalid", due: false, daysDiff: null, reviewDate, short: "复盘日期无效", label: `复盘日期无效（${reviewDate}）` };
    }
    const todayStr = String(todayYmd ?? "").trim() || (() => {
      const now = new Date();
      const pad = (n) => String(n).padStart(2, "0");
      return `${now.getFullYear()}-${pad(now.getMonth() + 1)}-${pad(now.getDate())}`;
    })();
    const todayDay = parseYmdDayNumber(todayStr);
    if (todayDay == null) {
      return { kind: "scheduled", due: false, daysDiff: null, reviewDate, short: `复盘 ${reviewDate}`, label: `计划复盘日 ${reviewDate}` };
    }
    const daysDiff = targetDay - todayDay;
    if (daysDiff < 0) {
      const overdue = -daysDiff;
      return {
        kind: "overdue",
        due: true,
        daysDiff,
        reviewDate,
        short: `复盘已到期 ${overdue} 天`,
        label: `已过复盘日 ${overdue} 天（${reviewDate}）`,
      };
    }
    if (daysDiff === 0) {
      return {
        kind: "today",
        due: true,
        daysDiff: 0,
        reviewDate,
        short: "今日复盘",
        label: `今日到期复盘（${reviewDate}）`,
      };
    }
    if (daysDiff <= 7) {
      return {
        kind: "soon",
        due: false,
        daysDiff,
        reviewDate,
        short: `${daysDiff} 天后复盘`,
        label: `距复盘还有 ${daysDiff} 天（${reviewDate}）`,
      };
    }
    return {
      kind: "scheduled",
      due: false,
      daysDiff,
      reviewDate,
      short: `复盘 ${reviewDate}`,
      label: `计划复盘日 ${reviewDate}（还有 ${daysDiff} 天）`,
    };
  }

  /**
   * 草稿与已保存日志的比较快照：文本去空白，计划批次统一成文本
   * （表单原始输入与已保存的数字可比）。只用于判断「是否有未保存的修改」。
   */
  function compassLogSnapshot(raw) {
    const r = raw || {};
    const text = (v) => String(v ?? "").trim();
    const batches = r.plannedBatches ?? r.planned_batches;
    return {
      horizon: text(r.horizon),
      riskBudget: text(r.riskBudget ?? r.risk_budget),
      plannedBatches: batches == null || batches === "" ? "" : text(batches),
      triggers: text(r.triggers),
      counterfactual: text(r.counterfactual),
      reviewDate: text(r.reviewDate ?? r.review_date),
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

  // 2026-12-16 浏览模式研报口径：依赖本机文件/OCR/研报写盘的研报命令在 serve/demo
  // 统一不可用（与 commands.rs / web-adapter 的 unsupported 一致）；Tauri 保持全可用。
  const RESEARCH_DESKTOP_ONLY_COMMANDS = Object.freeze([
    "build_research_snapshot",
    "generate_research_report",
    "save_research_bundle",
    "export_research_bundle",
    "export_evidence_pack",
    "import_research_bundle",
    "parse_financial_text",
    "save_financial_report",
    "preview_sse50_financials_csv",
    "import_sse50_financials_csv",
  ]);
  function researchActionPolicy(runtime, cmd) {
    const desktopOnly = runtime !== "tauri" && RESEARCH_DESKTOP_ONLY_COMMANDS.includes(cmd);
    return { blocked: desktopOnly, desktopOnly, label: desktopOnly ? "仅桌面版" : "" };
  }

  /** 1.7.0 海外域只读证据视图（纯格式化与字段规范化；不复算、不改写缺失状态）。 */
  function overseasResearchView(data) {
    const raw = data || {};
    const num = (v) => (v != null && Number.isFinite(Number(v)) ? Number(v) : null);
    const t = raw.treasury || {};
    const fx = raw.fx || {};
    const fxKind = String(fx.kind ?? "");
    const fxKindLabel = fxKind === "central_parity"
      ? "CFETS 官方中间价"
      : fxKind === "offshore_spot_fallback"
        ? "离岸参考（非中间价）"
        : (fxKind || "—");
    const indices = (Array.isArray(raw.indices) ? raw.indices : []).map((idx) => ({
      code: String(idx?.code ?? ""),
      name: String(idx?.name ?? ""),
      secid: String(idx?.secid ?? ""),
      timezone: String(idx?.timezone ?? raw.us_timezone ?? "America/New_York"),
      status: String(idx?.status ?? "missing"),
      statusLabel: statusLabel(idx?.status),
      tradeDate: String(idx?.trade_date ?? ""),
      close: num(idx?.close),
      change1dPct: num(idx?.change_1d_pct),
      return20dPct: num(idx?.return_20d_pct),
      ma200: num(idx?.ma200),
      ma200Position: String(idx?.ma200_position ?? ""),
      ma200Status: String(idx?.ma200_status ?? "missing"),
      samples: Number.isFinite(Number(idx?.samples)) ? Number(idx.samples) : 0,
      source: String(idx?.source ?? ""),
      valuationStatus: String(idx?.valuation_status ?? "missing"),
      valuationStatusLabel: statusLabel(idx?.valuation_status ?? "missing"),
      valuationReason: String(idx?.valuation_reason ?? "OVERSEAS_INDEX_VALUATION_UNLICENSED"),
      reason: String(idx?.reason ?? ""),
    }));
    const qdiiEtfs = (Array.isArray(raw.qdii_etfs) ? raw.qdii_etfs : []).map((e) => ({
      fundCode: String(e?.fund_code ?? ""),
      fundName: String(e?.fund_name ?? ""),
      tracksIndex: String(e?.tracks_index ?? ""),
      tracksName: String(e?.tracks_name ?? ""),
      currency: String(e?.currency ?? "CNY"),
      timezone: String(e?.timezone ?? raw.cn_timezone ?? "Asia/Shanghai"),
      close: num(e?.close),
      closeDate: String(e?.close_date ?? ""),
      unitNav: num(e?.unit_nav),
      navDate: String(e?.nav_date ?? ""),
      premiumAsOf: String(e?.premium_as_of ?? ""),
      premiumPct: num(e?.premium_pct),
      premiumStatus: String(e?.premium_status ?? "missing"),
      premiumStatusLabel: statusLabel(e?.premium_status ?? "missing"),
      premiumReason: String(e?.premium_reason ?? ""),
      avgAmount20dYi: num(e?.avg_amount_20d_yi),
      source: String(e?.source ?? ""),
    }));
    const cal = raw.us_calendar || {};
    const sess = String(cal.session_status ?? "");
    const sessionLabel = sess === "after_close"
      ? "美股已收盘"
      : sess === "intraday_or_settling"
        ? "美股盘中/结算中"
        : sess === "pre_market"
          ? "美股盘前"
          : sess === "closed"
            ? (cal.holiday_name ? `休市（${cal.holiday_name}）` : "周末休市")
            : "—";
    return {
      schema: String(raw.schema ?? "shisui-overseas/1"),
      generatedAt: String(raw.generated_at ?? ""),
      demo: raw.demo === true,
      usTimezone: String(raw.us_timezone ?? "America/New_York"),
      cnTimezone: String(raw.cn_timezone ?? "Asia/Shanghai"),
      usCalendar: {
        etDate: String(cal.et_date ?? ""),
        etTime: String(cal.et_time ?? ""),
        etOffset: String(cal.et_offset ?? ""),
        isTradingDay: cal.is_trading_day === true,
        holidayName: String(cal.holiday_name ?? ""),
        earlyCloseName: String(cal.early_close_name ?? ""),
        sessionStatus: sess,
        sessionLabel,
        targetTradeDate: String(cal.target_trade_date ?? ""),
        calendarSource: String(cal.calendar_source ?? ""),
      },
      treasury: {
        status: String(t.status ?? "missing"),
        statusLabel: statusLabel(t.status ?? "missing"),
        asOf: String(t.as_of ?? ""),
        timezone: String(t.timezone ?? raw.us_timezone ?? "America/New_York"),
        source: String(t.source ?? ""),
        licenseNote: String(t.license_note ?? ""),
        y10Pct: num(t.y10_pct),
        y2Pct: num(t.y2_pct),
        spread2s10sPp: num(t.spread_2s10s_pp),
        tips10Pct: num(t.tips10_pct),
        tipsAsOf: String(t.tips_as_of ?? ""),
        breakeven10Pct: num(t.breakeven10_pct),
        reason: String(t.reason ?? ""),
      },
      fx: {
        status: String(fx.status ?? "missing"),
        statusLabel: statusLabel(fx.status ?? "missing"),
        pair: String(fx.pair ?? "USD/CNY"),
        rate: num(fx.rate),
        asOf: String(fx.as_of ?? ""),
        publishedAt: String(fx.published_at ?? ""),
        timezone: String(fx.timezone ?? raw.cn_timezone ?? "Asia/Shanghai"),
        source: String(fx.source ?? ""),
        kind: fxKind,
        kindLabel: fxKindLabel,
        reason: String(fx.reason ?? ""),
      },
      indices,
      qdiiEtfs,
      overlapWarning: String(raw.overlap_warning ?? ""),
      gaps: Array.isArray(raw.gaps) ? raw.gaps.map(String) : [],
      notes: Array.isArray(raw.notes) ? raw.notes.map(String) : [],
    };
  }

  /** 安全 HTML 转义（纯函数，用于软件内每日研判 Markdown 渲染，杜绝原始 HTML/脚本注入）。 */
  function escMdHtml(text) {
    return String(text ?? "")
      .replace(/&/g, "&amp;")
      .replace(/</g, "&lt;")
      .replace(/>/g, "&gt;")
      .replace(/"/g, "&quot;")
      .replace(/'/g, "&#39;");
  }

  /** 行内 Markdown 渲染：先全量转义 HTML，再仅解析 `code` 与 **bold**，绝不渲染原始标签或不受信任链接。 */
  function renderMdInline(raw) {
    const escaped = escMdHtml(raw);
    const parts = escaped.split("`");
    let out = "";
    for (let i = 0; i < parts.length; i += 1) {
      if (i % 2 === 1 && i < parts.length - 1) {
        out += `<code>${parts[i]}</code>`;
      } else {
        const chunk = i % 2 === 1 ? "`" + parts[i] : parts[i];
        out += chunk.replace(/\*\*([^*\n]+?)\*\*/g, "<strong>$1</strong>");
      }
    }
    return out;
  }

  function splitMdTableRow(line) {
    let trimmed = line.trim();
    if (trimmed.startsWith("|")) trimmed = trimmed.slice(1);
    if (trimmed.endsWith("|")) trimmed = trimmed.slice(0, -1);
    return trimmed.split("|").map((c) => c.trim());
  }

  function isMdTableSeparator(line) {
    const t = String(line ?? "").trim();
    return /^\|?\s*:?-{3,}:?\s*(\|\s*:?-{3,}:?\s*)+\|?$/.test(t);
  }

  const REPORT_NUM_HEADERS = new Set([
    "PE", "样本", "分位", "现价", "成本", "份额", "浮动盈亏", "代码", "截至", "数值", "管理/托管费",
  ]);

  function reportCellClass(header, rawValue) {
    const h = String(header ?? "").trim();
    const v = String(rawValue ?? "").trim();
    const classes = [];
    if (REPORT_NUM_HEADERS.has(h)) classes.push("num");
    if (h === "浮动盈亏") {
      if (/^\+\d/.test(v)) classes.push("val-up");
      else if (/^-\d/.test(v)) classes.push("val-down");
    }
    return classes.length ? ` class="${classes.join(" ")}"` : "";
  }

  function renderReportTableCell(header, rawValue) {
    const h = String(header ?? "").trim();
    const v = String(rawValue ?? "").trim();
    if (h === "状态") {
      const tone = v === "可用" || v === "verified"
        ? "ok"
        : v === "过期"
          ? "warn"
          : v === "不适用"
            ? "dim"
            : "muted";
      return `<span class="report-pill report-pill-${tone}">${escMdHtml(v || "—")}</span>`;
    }
    if (h === "技术语气") {
      const tone = v === "偏强" ? "up" : v === "偏弱" ? "down" : v === "中性" ? "neutral" : "muted";
      return `<span class="report-pill report-pill-${tone}">${escMdHtml(v || "—")}</span>`;
    }
    if (h === "原因码" && v && v !== "—") {
      return `<code class="report-code-tag">${escMdHtml(v)}</code>`;
    }
    return renderMdInline(v);
  }

  function shortTocLabel(heading) {
    return String(heading ?? "").trim().replace(/（[^）]*）$/g, "").trim();
  }

  /**
   * 将每日研判 Markdown 转为软件内只读排版 HTML（纯函数，Node 可测）。
   * 支持：报告题头、章节目录跳转条、分节卡片、2 列快照 KV 网格、多列表格（数值对齐/状态徽标/原因码胶囊）、
   * 嵌套列表、引用块（含 ⚠️ 提示态）、分割线、强调导语、加粗与行内代码；全量先做 HTML 转义杜绝 XSS。
   */
  function renderDailyReportMarkdown(md) {
    const source = String(md ?? "").replace(/\r\n/g, "\n").replace(/\r/g, "\n");
    if (!source.trim()) return "";
    const lines = source.split("\n");
    const heroBlocks = [];
    const sections = [];
    let currentSection = null;
    const pushBlock = (html) => {
      if (currentSection) currentSection.blocks.push(html);
      else heroBlocks.push(html);
    };

    let i = 0;
    while (i < lines.length) {
      const line = lines[i];
      const trimmed = line.trim();
      if (!trimmed) {
        i += 1;
        continue;
      }
      // 分割线
      if (/^-{3,}$/.test(trimmed) || /^\*{3,}$/.test(trimmed)) {
        pushBlock('<hr class="report-md-hr">');
        i += 1;
        continue;
      }
      // 标题 h1~h4（## 自动切分章节卡片并进入目录导航）
      const hMatch = /^(#{1,4})\s+(.+)$/.exec(trimmed);
      if (hMatch) {
        const level = hMatch[1].length;
        const text = hMatch[2].trim();
        if (level === 2) {
          const secId = `report-sec-${sections.length + 1}`;
          currentSection = {
            id: secId,
            title: text,
            tocLabel: shortTocLabel(text),
            blocks: [`<h2>${renderMdInline(text)}</h2>`],
          };
          sections.push(currentSection);
        } else {
          pushBlock(`<h${level}>${renderMdInline(text)}</h${level}>`);
        }
        i += 1;
        continue;
      }
      // 管道表格（首行含 | 且次行为分隔行）
      if (trimmed.includes("|") && i + 1 < lines.length && isMdTableSeparator(lines[i + 1])) {
        const headers = splitMdTableRow(trimmed);
        i += 2;
        const rows = [];
        while (i < lines.length && lines[i].trim().includes("|")) {
          rows.push(splitMdTableRow(lines[i]));
          i += 1;
        }
        // 2 列「指标 / 数值」类快照表渲染为双列键值网格，更易扫读。
        if (headers.length === 2 && headers[0] === "指标" && headers[1] === "数值") {
          const items = rows
            .map((cells) => `<div class="report-md-kv-item"><dt>${renderMdInline(cells[0] ?? "")}</dt><dd>${renderMdInline(cells[1] ?? "")}</dd></div>`)
            .join("");
          pushBlock(`<dl class="report-md-kv">${items}</dl>`);
        } else {
          const ths = headers
            .map((h) => `<th${REPORT_NUM_HEADERS.has(h) ? ' class="num"' : ""}>${renderMdInline(h)}</th>`)
            .join("");
          const trs = rows
            .map((cells) => {
              const tds = headers
                .map((h, idx) => `<td${reportCellClass(h, cells[idx] ?? "")}>${renderReportTableCell(h, cells[idx] ?? "")}</td>`)
                .join("");
              return `<tr>${tds}</tr>`;
            })
            .join("");
          pushBlock(`<div class="table-scroll report-md-table-wrap" tabindex="0"><table class="report-md-table"><thead><tr>${ths}</tr></thead><tbody>${trs}</tbody></table></div>`);
        }
        continue;
      }
      // 引用块
      if (/^>\s?/.test(trimmed)) {
        const qLines = [];
        while (i < lines.length && /^>\s?/.test(lines[i].trim())) {
          qLines.push(lines[i].trim().replace(/^>\s?/, ""));
          i += 1;
        }
        const warn = qLines.some((q) => q.includes("⚠️"));
        pushBlock(`<blockquote class="report-md-quote${warn ? " warn" : ""}">${qLines.map((q) => renderMdInline(q)).join("<br>")}</blockquote>`);
        continue;
      }
      // 无序列表（支持缩进二级子项如 `  - 口径：...`）
      if (/^\s*[-*]\s+/.test(line)) {
        const items = [];
        while (i < lines.length && /^\s*[-*]\s+/.test(lines[i])) {
          const m = /^(\s*)[-*]\s+(.+)$/.exec(lines[i]);
          const indent = m[1].length;
          const body = m[2].trim();
          if (indent >= 2 && items.length > 0) {
            items[items.length - 1].children.push(body);
          } else {
            items.push({ text: body, children: [] });
          }
          i += 1;
        }
        const liHtml = items
          .map((it) => {
            const sub = it.children.length
              ? `<ul class="report-md-sublist">${it.children.map((c) => `<li>${renderMdInline(c)}</li>`).join("")}</ul>`
              : "";
            return `<li>${renderMdInline(it.text)}${sub}</li>`;
          })
          .join("");
        pushBlock(`<ul class="report-md-list">${liHtml}</ul>`);
        continue;
      }
      // 有序列表
      if (/^\d+\.\s+/.test(trimmed)) {
        const items = [];
        while (i < lines.length && /^\d+\.\s+/.test(lines[i].trim())) {
          items.push(lines[i].trim().replace(/^\d+\.\s+/, ""));
          i += 1;
        }
        pushBlock(`<ol class="report-md-list">${items.map((it) => `<li>${renderMdInline(it)}</li>`).join("")}</ol>`);
        continue;
      }
      // 普通段落
      const pLines = [];
      while (i < lines.length) {
        const cur = lines[i].trim();
        if (
          !cur ||
          /^(#{1,4})\s+/.test(cur) ||
          /^-{3,}$/.test(cur) ||
          /^>\s?/.test(cur) ||
          /^\s*[-*]\s+/.test(lines[i]) ||
          /^\d+\.\s+/.test(cur) ||
          (cur.includes("|") && i + 1 < lines.length && isMdTableSeparator(lines[i + 1]))
        ) {
          break;
        }
        pLines.push(cur);
        i += 1;
      }
      if (pLines.length) {
        const isLead = pLines.length === 1 && /^\*\*[^*]+\*\*$/.test(pLines[0]);
        pushBlock(`<p${isLead ? ' class="report-md-lead"' : ""}>${pLines.map((p) => renderMdInline(p)).join("<br>")}</p>`);
      } else {
        i += 1;
      }
    }

    const out = [];
    if (heroBlocks.length) {
      out.push(`<header class="report-md-hero">${heroBlocks.join("\n")}</header>`);
    }
    if (sections.length >= 2) {
      const navBtns = sections
        .map((s) => `<button type="button" class="report-toc-btn" data-report-sec="${escMdHtml(s.id)}">${escMdHtml(s.tocLabel)}</button>`)
        .join("");
      out.push(`<nav class="report-md-toc" aria-label="报告章节导航"><span class="report-toc-label">章节</span>${navBtns}</nav>`);
    }
    for (const sec of sections) {
      out.push(`<section class="report-md-section" id="${escMdHtml(sec.id)}">${sec.blocks.join("\n")}</section>`);
    }
    return out.join("\n");
  }

  function dailyReportExportFileName(doc) {
    const rawDate = String(doc?.date ?? doc?.id ?? "").replace(/[^0-9-]/g, "");
    return rawDate ? `拾穗-每日研判-${rawDate}.md` : "拾穗-每日研判.md";
  }

  return {
    fmtPct,
    researchActionPolicy,
    RESEARCH_DESKTOP_ONLY_COMMANDS,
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
    overseasResearchView,
    renderDailyReportMarkdown,
    dailyReportExportFileName,
    compassMetricLabel,
    compassReasonLabel,
    compassStateLabel,
    compassStateChip,
    compassPct01,
    compassFixed,
    klineReasonDetail,
    sourceNote,
    compassEvalSuffix,
    reportDegradationNote,
    aiOutboundNote,
    compassReadinessView,
    compassAssessmentView,
    compassWalkforwardView,
    compassDecisionLogView,
    compassPlannedBatchesIssue,
    compassReviewReminder,
    compassLogSnapshot,
  };
});
