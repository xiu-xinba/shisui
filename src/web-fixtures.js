/* 网页预览演示数据：纯数据构造，不读写 DOM、不碰 localStorage。
   所有数值均为固定演示快照（trade_date 2026-11-24），界面会明确标注「演示数据」。
   本文件只供 web-adapter.js 调用；桌面端加载后不产生任何副作用。 */
(function (root) {
  "use strict";

  const TRADE_DATE = "2026-11-24";
  const LAST_PRICE = 3954.57;
  const LAST_PCT = -0.0062;
  const QUOTE_SOURCE = "网页演示报价";
  const DEMO_HOLDINGS = [
    { code: "510300", name: "沪深300ETF", cost: 3.82, shares: 10000 },
    { code: "510500", name: "中证500ETF", cost: 5.72, shares: 8000 },
    { code: "510880", name: "红利ETF", cost: 3.05, shares: 15000 },
    { code: "159915", name: "创业板ETF", cost: 2.18, shares: 12000 },
    { code: "588000", name: "科创50ETF", cost: 0.95, shares: 20000 },
  ];
  const DEMO_PRICES = { "510300": 3.912, "510500": 5.468, "510880": 3.215, "159915": 2.036, "588000": 0.982 };

  function pad2(n) {
    return String(n).padStart(2, "0");
  }

  function isoOf(date) {
    return `${date.getUTCFullYear()}-${pad2(date.getUTCMonth() + 1)}-${pad2(date.getUTCDate())}`;
  }

  function weekdaysEnding(endIso, count) {
    const parts = endIso.split("-").map(Number);
    const cursor = new Date(Date.UTC(parts[0], parts[1] - 1, parts[2]));
    const out = [];
    while (out.length < count) {
      const day = cursor.getUTCDay();
      if (day !== 0 && day !== 6) out.push(isoOf(cursor));
      cursor.setUTCDate(cursor.getUTCDate() - 1);
    }
    return out.reverse();
  }

  function codeHash(code) {
    let hash = 2166136261;
    for (const ch of String(code ?? "")) {
      hash ^= ch.charCodeAt(0);
      hash = Math.imul(hash, 16777619);
    }
    return hash >>> 0;
  }

  function quoteFor(code) {
    const key = String(code ?? "").trim();
    if (DEMO_PRICES[key]) return DEMO_PRICES[key];
    const hash = codeHash(key);
    return Number((1 + (hash % 5000) / 1000).toFixed(3));
  }

  function demoHoldings() {
    return DEMO_HOLDINGS.map((row) => ({ ...row, source: "演示数据", as_of: TRADE_DATE }));
  }

  function quoteOf(code) {
    return { code, price: quoteFor(code), date: TRADE_DATE, source: QUOTE_SOURCE };
  }

  function buildQuoteSnapshot(holdings) {
    const list = Array.isArray(holdings) ? holdings : [];
    const quotes = list.map((holding) => {
      const code = String(holding?.code ?? "").trim();
      if (!/^\d{6}$/.test(code)) {
        return { code, price: null, date: "", source: "", error: "代码格式无效（需 6 位数字）" };
      }
      return quoteOf(code);
    });
    return { id: `web-${TRADE_DATE}`, created_at: `${TRADE_DATE}T15:00:00+08:00`, quotes };
  }

  function indexPoints() {
    const dates = weekdaysEnding(TRADE_DATE, 260);
    const previous = LAST_PRICE / (1 + LAST_PCT);
    const raw = [];
    for (let i = 0; i < 260; i++) {
      raw.push(1 + 0.00035 * i + 0.075 * Math.sin(i / 19.7) + 0.028 * Math.sin(i / 6.1));
    }
    const scale = previous / raw[258];
    const closes = raw.map((value) => Number((value * scale).toFixed(2)));
    closes[259] = LAST_PRICE;
    return dates.map((date, i) => ({
      date,
      close: closes[i],
      volume: Math.round(2.4e8 + 9e7 * Math.sin(i / 9.3) + 4e7 * Math.cos(i / 4.2)),
    }));
  }

  function peRows() {
    return [
      {
        index_code: "000300", name: "沪深300", status: "available", pe: 13.8, pct: 0.46,
        band: "历史中段", sample: 612, window_start: "2022-01-04", window_end: TRADE_DATE,
        as_of: TRADE_DATE, reason: "OK", detail: "网页演示：近 5 个自然年 PE 分位（示例数值）。",
      },
      {
        index_code: "000905", name: "中证500", status: "available", pe: 28.4, pct: 0.62,
        band: "历史中段", sample: 608, window_start: "2022-01-04", window_end: TRADE_DATE,
        as_of: TRADE_DATE, reason: "OK", detail: "网页演示：近 5 个自然年 PE 分位（示例数值）。",
      },
      {
        index_code: "399673", name: "创业板50", status: "available", pe: 33.1, pct: 0.31,
        band: "历史中段", sample: 601, window_start: "2022-01-04", window_end: TRADE_DATE,
        as_of: TRADE_DATE, reason: "OK", detail: "网页演示：近 5 个自然年 PE 分位（示例数值）。",
      },
    ];
  }

  function valuations() {
    const hist = (seed) => Array.from({ length: 20 }, (_, i) => 8 + ((seed * 7 + i * 5) % 30));
    return [
      { name: "上证50", value: 2680.5, pct: 0.48, as_of: TRADE_DATE, hist: hist(1), min: 2100, max: 4100 },
      { name: "沪深300", value: LAST_PRICE, pct: 0.55, as_of: TRADE_DATE, hist: hist(2), min: 3000, max: 5900 },
      { name: "中证500", value: 5842.1, pct: 0.63, as_of: TRADE_DATE, hist: hist(3), min: 4000, max: 9000 },
    ];
  }

  function spreads() {
    return {
      dividend_spread: {
        status: "available", value: 1.42, as_of: TRADE_DATE, history_len: 240, pct: 0.58,
        history_value: 1.38, history_as_of: "2026-11-20", reason: "OK",
        detail: "网页演示：沪深300股息率 − 10 年国债，同日对齐（示例数值）。",
      },
      earnings_spread: {
        status: "available", value: 4.54, as_of: TRADE_DATE, history_len: 240, pct: 0.63,
        history_value: 4.41, history_as_of: "2026-11-20", reason: "OK",
        detail: "网页演示：沪深300盈利收益率 − 10 年国债，同日对齐（示例数值）。",
      },
    };
  }

  function marketObservations() {
    const asOf = TRADE_DATE;
    return [
      {
        key: "sentiment:amount", label: "两市成交额 9,164 亿元", status: "available",
        value: "9,164 亿元", as_of: asOf, band: null, detail: "网页演示：两市成交额（示例数值）。",
        source: "book:lidaxiao", reason: "OK",
      },
      {
        key: "sentiment:vol", label: "上证量能 120 日分位 38%", status: "available",
        value: "120 日分位 38%", as_of: asOf, band: null, detail: "网页演示：量能分位（示例数值）。",
        source: "book:lidaxiao", reason: "OK",
      },
      {
        key: "sentiment:temperature", label: "市场温度 56.7 / 100（中性）", status: "available",
        value: "56.7 / 100", as_of: asOf, band: "中性", detail: "网页演示：温度由价格与量能合成（示例数值）。",
        source: "exp:shisui", reason: "OK",
      },
      {
        key: "structure:spread20", label: "上证50 − 创业板50 近 20 日收益差 20.6 个百分点", status: "available",
        value: "20.6 个百分点", as_of: asOf, band: "核心资产占优", detail: "网页演示：结构分化（示例数值）。",
        source: "book:lidaxiao", reason: "OK",
      },
      {
        key: "leverage:margin", label: "融资余额 1.94 万亿元，占流通市值 2.31%", status: "available",
        value: "1.94 万亿元 · 2.31%", as_of: asOf, band: null, detail: "网页演示：两融水位（示例数值）。",
        source: "book:lidaxiao", reason: "OK",
      },
      {
        key: "proxy:etf", label: "510300 成交量 60 日分位 98%", status: "available",
        value: "60 日分位 98%", as_of: asOf, band: null, detail: "网页演示：ETF 活跃度代理（示例数值）。",
        source: "proxy:etf-agent", reason: "OK",
      },
    ];
  }

  function buildMarketSnapshot() {
    const pe = peRows();
    return {
      trade_date: TRADE_DATE,
      data_mode: "online",
      pack_id: null,
      pack_as_of: null,
      idx_points: indexPoints(),
      last_price: LAST_PRICE,
      last_pct: LAST_PCT,
      adv: 4400,
      dec: 650,
      flat: 120,
      amount_yi: 9164,
      vol_pct: 0.38,
      price_missing: false,
      pct_missing: false,
      amount_missing: false,
      vol_missing: false,
      temperature_missing: false,
      valuations: valuations(),
      pe_rows: pe,
      margin: { rzye_yi: 19400, pct_float: 2.31, chg20: 0.018, net_buy_10d_yi: 126, as_of: TRADE_DATE },
      dividend: { dy: 4.13, date: TRADE_DATE },
      etf_vol_pct: 0.98,
      bond10: 2.71,
      bond_as_of: TRADE_DATE,
      erp: { erp: 4.54, pct: 0.63 },
      indices: [
        { name: "上证50", price: 2668.42, pct: 0.0031 },
        { name: "沪深300", price: LAST_PRICE, pct: LAST_PCT },
        { name: "中证500", price: 5842.1, pct: 0.0124 },
        { name: "创业板50", price: 3210.75, pct: -0.0188 },
        { name: "科创50", price: 1038.66, pct: 0.0212 },
      ],
      spread20: 0.206,
      temperature: 56.7,
      band: "中性",
      risks: [],
      source_note: "网页演示快照（非实时）",
      stale: false,
      sources: [
        { key: "hs300", label: "沪深300行情", data_date: TRADE_DATE, cache_date: null, stale: false, source: "网页演示", reason: "OK", status: "available", origin: "online" },
        { key: "pe", label: "指数 PE", data_date: TRADE_DATE, cache_date: null, stale: false, source: "网页演示", reason: "OK", status: "available", origin: "online" },
        { key: "dividend", label: "股息率与国债", data_date: TRADE_DATE, cache_date: null, stale: false, source: "网页演示", reason: "OK", status: "available", origin: "online" },
        { key: "margin", label: "两融余额", data_date: TRADE_DATE, cache_date: null, stale: false, source: "网页演示", reason: "OK", status: "available", origin: "online" },
      ],
      review: {
        rule_version: "web-demo/1",
        eval_date: TRADE_DATE,
        pe,
        dividend_spread: spreads().dividend_spread,
        earnings_spread: spreads().earnings_spread,
        market: marketObservations(),
        conflicts: [],
        badge: "情绪与量能常态",
        summary: "演示快照：PE 分位处于历史中段，量能与情绪未见极端，结构分化与杠杆水位为示例读数；所有数值均非实时行情。",
      },
    };
  }

  function buildPortfolioReview(holdings, quotes) {
    const list = Array.isArray(holdings) ? holdings : [];
    const priceOf = new Map();
    (Array.isArray(quotes) ? quotes : []).forEach((quote) => {
      const code = String(quote?.code ?? "").trim();
      if (code && Number(quote?.price) > 0) priceOf.set(code, Number(quote.price));
    });
    let quoted = 0;
    let unquoted = 0;
    list.forEach((holding) => {
      const price = priceOf.get(String(holding?.code ?? "").trim());
      const shares = Number(holding?.shares) || 0;
      if (price > 0 && shares > 0) quoted += price * shares;
      else unquoted += 1;
    });
    return {
      rule_version: "web-demo/1",
      index_exposures: [],
      quoted_market_value: quoted,
      unquoted_count: unquoted,
      unverified_count: list.length,
      research_priority: {
        status: "not_ready",
        open_items: [
          "网页预览未接入基金档案：同指数暴露无法核验，不参与聚合",
          "资金纪律确认只保存在当前浏览器本地存储",
          "演示行情不代表真实市场，估值证据不可用于决策",
        ],
      },
      available_valuation_indexes: [],
      risk_note: "网页预览不核验事件类风险。",
    };
  }

  function buildEtfMetrics(fundCode) {
    const missing = (detail) => ({
      status: "missing",
      as_of: null,
      cache_date: null,
      stale: false,
      reason: "WEB_PREVIEW",
      detail,
    });
    return {
      binding: {
        fund_code: fundCode,
        status: "not_registered",
        index_name: "",
        index_code: "",
        source_url: "",
        verified_at: "",
        management_fee: "",
        custody_fee: "",
        dividend_note: "",
        verification_note: "网页预览未接入基金档案",
      },
      metrics: {
        rule_version: "web-demo/1",
        fund_code: fundCode,
        nav_as_of: null,
        nav_latest: null,
        nav_source: missing("网页预览未接入净值数据。"),
        quote_source: missing("网页预览未接入 ETF 收盘价序列。"),
        index_source: missing("网页预览未接入跟踪指数行情。"),
        premium: {
          status: "missing",
          value: null,
          as_of: null,
          close: null,
          nav: null,
          reason: "WEB_PREVIEW",
          detail: "网页预览不计算折溢价（缺少净值与同日收盘价）。",
        },
        tracking: {
          status: "missing",
          window: 0,
          difference: null,
          error_annualized: null,
          start: null,
          end: null,
          dividend_events: 0,
          reason: "WEB_PREVIEW",
          detail: "网页预览不计算跟踪偏离与误差（缺少净值与指数序列）。",
        },
      },
    };
  }

  function buildQuotaCards() {
    const now = Math.floor(Date.now() / 1000);
    return [
      {
        id: "opencode_go", name: "OpenCode Go", plan: "Go", status: "ok", status_text: "正常",
        windows: [{ label: "5 小时窗口", used_pct: 38, remaining_pct: 62, reset_text: "演示重置：2 小时后", detail: null }],
        note: "网页预览演示额度，非本机真实用量。", account: null,
        source: "OpenCode Go · 网页演示", updated_at: now,
      },
      {
        id: "codex", name: "Codex", plan: "—", status: "empty", status_text: "未检测到登录",
        windows: [], note: "网页预览：未读取 ~/.codex 登录（演示卡片）。", account: null,
        source: "Codex · 网页演示", updated_at: now,
      },
      {
        id: "copilot", name: "Copilot", plan: "Individual", status: "warn", status_text: "仅剩 8%",
        windows: [{ label: "本月", used_pct: 92, remaining_pct: 8, reset_text: "演示重置：5 天后", detail: null }],
        note: "网页预览演示额度，非本机真实用量。", account: null,
        source: "Copilot · 网页演示", updated_at: now,
      },
      {
        id: "claude", name: "Claude", plan: "Pro", status: "error", status_text: "网络错误",
        windows: [], note: "网页预览演示：模拟请求失败（NETWORK_DEMO）；真实额度请用桌面版读取。", account: null,
        source: "Claude · 网页演示", updated_at: now,
      },
    ];
  }

  function buildAppStatus() {
    return {
      version: "1.5.5-web",
      data_dir: "浏览器本地存储（网页预览）",
      cache_size: 0,
      report_count: 0,
      latest_report: null,
      latest_report_date: null,
      last_run: null,
      last_error: null,
      latest_write_error: null,
      task_enabled: false,
    };
  }

  /* ---------- 技术观察演示 ----------
     60 个交易日的确定性序列：代码数值 % 3 决定形状（上行 / V 型 / 下行），
     指标与五条观察按桌面端 TECH-01..05 的阈值生成，汇总语气由强/弱计数决定。
     演示持仓的数字尾数覆盖 0/1/2，保证三种语气都出现。 */
  const TONE_KINDS = ["strong", "neutral", "weak"];

  function toneKindOf(code) {
    const key = String(code ?? "").trim();
    if (/^\d{6}$/.test(key)) return TONE_KINDS[Number(key) % 3];
    return TONE_KINDS[codeHash(key) % 3];
  }

  function shapeFor(code) {
    const kind = toneKindOf(code);
    const values = [];
    if (kind === "strong") {
      for (let i = 0; i < 60; i++) values.push(1 + (0.2 * i) / 59 + 0.0015 * Math.sin(i / 5));
    } else if (kind === "weak") {
      for (let i = 0; i < 60; i++) values.push(1.2 - (0.3 * i) / 59 + 0.0015 * Math.sin(i / 5));
    } else {
      // 前 40 日回落、后 20 日单边修复：MA20<MA60（弱）、收盘>MA20（强）、
      // 20 日动量>0（强）、RSI 超买（弱）、60 日回撤 10% 左右（中性）→ 汇总中性。
      for (let i = 0; i < 60; i++) {
        const value = i < 40 ? 0.98 - (0.1755 * i) / 39 : 0.8045 + (0.074 * (i - 40)) / 19;
        values.push(value + (i < 40 ? 0.0012 * Math.sin(i / 4) : 0));
      }
    }
    return values;
  }

  function sma(values, n) {
    const slice = values.slice(-n);
    return slice.reduce((sum, value) => sum + value, 0) / slice.length;
  }

  function rsiLast(values, n) {
    const changes = [];
    for (let i = values.length - n; i < values.length; i++) changes.push(values[i] - values[i - 1]);
    let gain = 0;
    let loss = 0;
    changes.forEach((change) => {
      if (change > 0) gain += change;
      else loss -= change;
    });
    if (gain === 0 && loss === 0) return 50;
    if (loss === 0) return 100;
    if (gain === 0) return 0;
    const rs = gain / loss;
    return 100 - 100 / (1 + rs);
  }

  function annualVol(values, n) {
    const closes = values.slice(-(n + 1));
    const returns = [];
    for (let i = 1; i < closes.length; i++) returns.push(closes[i] / closes[i - 1] - 1);
    const mean = returns.reduce((sum, value) => sum + value, 0) / returns.length;
    const variance = returns.reduce((sum, value) => sum + (value - mean) ** 2, 0) / (returns.length - 1);
    return Math.sqrt(variance) * Math.sqrt(242);
  }

  function signalMetrics(closes) {
    const last = closes[closes.length - 1];
    return {
      ma20: sma(closes, 20),
      ma60: sma(closes, 60),
      ret20: last / closes[closes.length - 21] - 1,
      rsi14: rsiLast(closes, 14),
      dd60: (Math.max(...closes) - last) / Math.max(...closes),
      ann_vol: annualVol(closes, 20),
      last_close: last,
    };
  }

  function observationsFor(metrics) {
    const { ma20, ma60, ret20, rsi14, dd60, last_close: last } = metrics;
    const observations = [];
    observations.push(
      last > ma20
        ? { key: "tech:ma20", label: `收盘 ${last.toFixed(3)} 在 MA20(${ma20.toFixed(3)}) 上方，短线偏强`, tone: "strong", basis: "收盘价高于 MA20（实验参数）" }
        : { key: "tech:ma20", label: `收盘 ${last.toFixed(3)} 跌破 MA20(${ma20.toFixed(3)})，短线偏弱`, tone: "weak", basis: "收盘价低于 MA20（实验参数）" }
    );
    observations.push(
      ma20 > ma60
        ? { key: "tech:ma_align", label: "MA20 > MA60，中期多头排列", tone: "strong", basis: "MA20 与 MA60 相对位（实验参数）" }
        : { key: "tech:ma_align", label: "MA20 < MA60，中期空头排列", tone: "weak", basis: "MA20 与 MA60 相对位（实验参数）" }
    );
    if (ret20 > 0) {
      observations.push({ key: "tech:ret20", label: `20 日动量 ${(ret20 * 100 >= 0 ? "+" : "")}${(ret20 * 100).toFixed(1)}%`, tone: "strong", basis: "20 日收益差 >0（实验参数）" });
    } else if (ret20 < -0.05) {
      observations.push({ key: "tech:ret20", label: `20 日动量 ${(ret20 * 100).toFixed(1)}%，偏弱`, tone: "weak", basis: "20 日收益差 <−5%（实验参数）" });
    } else {
      observations.push({ key: "tech:ret20", label: `20 日动量 ${(ret20 * 100).toFixed(1)}%`, tone: "neutral", basis: "20 日收益差在 ±5% 内视为中性（实验参数）" });
    }
    if (rsi14 > 70) {
      observations.push({ key: "tech:rsi", label: `RSI(14)=${rsi14.toFixed(0)} 超买，交易偏热`, tone: "weak", basis: "RSI(14) >70 视为超买（实验参数）" });
    } else if (rsi14 < 30) {
      observations.push({ key: "tech:rsi", label: `RSI(14)=${rsi14.toFixed(0)} 偏超卖`, tone: "strong", basis: "RSI(14) <30 视为偏超卖（实验参数）" });
    } else {
      observations.push({ key: "tech:rsi", label: `RSI(14)=${rsi14.toFixed(0)}`, tone: "neutral", basis: "RSI(14) 在 30–70 之间视为中性（实验参数）" });
    }
    if (dd60 < 0.01) {
      observations.push({ key: "tech:dd60", label: `距 60 日高点仅 ${(dd60 * 100).toFixed(1)}%，接近创新高`, tone: "strong", basis: "60 日回撤 <1%（实验参数）" });
    } else if (dd60 > 0.15) {
      observations.push({ key: "tech:dd60", label: `距 60 日高点回撤 ${(dd60 * 100).toFixed(1)}%，趋势偏弱`, tone: "weak", basis: "60 日回撤 >15%（实验参数）" });
    } else {
      observations.push({ key: "tech:dd60", label: `距 60 日高点回撤 ${(dd60 * 100).toFixed(1)}%`, tone: "neutral", basis: "60 日回撤在 1%–15% 之间视为中性（实验参数）" });
    }
    return observations;
  }

  function aggregateTone(observations) {
    const strong = observations.filter((item) => item.tone === "strong").length;
    const weak = observations.filter((item) => item.tone === "weak").length;
    return strong > weak ? "strong" : weak > strong ? "weak" : "neutral";
  }

  function buildSignals(holdings, quotes) {
    const list = Array.isArray(holdings) ? holdings : [];
    const quoteByCode = new Map();
    (Array.isArray(quotes) ? quotes : []).forEach((quote) => {
      const code = String(quote?.code ?? "").trim();
      if (code) quoteByCode.set(code, quote);
    });
    const dates = weekdaysEnding(TRADE_DATE, 60);
    return list.map((holding) => {
      const code = String(holding?.code ?? "").trim();
      const name = String(holding?.name ?? "").trim();
      if (!/^\d{6}$/.test(code)) {
        return {
          holding: { code, name },
          tech: null,
          quote: null,
          error: "代码格式无效（需 6 位数字）",
          closes: [],
          dates: [],
        };
      }
      const supplied = quoteByCode.get(code);
      const price = supplied && Number(supplied.price) > 0 ? Number(supplied.price) : quoteFor(code);
      const raw = shapeFor(code);
      const factor = price / raw[raw.length - 1];
      const closes = raw.map((value) => Number((value * factor).toFixed(4)));
      const metrics = signalMetrics(closes);
      const observations = observationsFor(metrics);
      return {
        holding: { code, name },
        tech: {
          code,
          name: name || code,
          tone: aggregateTone(observations),
          metrics,
          observations,
        },
        dates,
        closes,
        quote: {
          price,
          date: supplied?.date || TRADE_DATE,
          source: supplied?.source || QUOTE_SOURCE,
        },
      };
    });
  }

  /* ---------- 1.4.0c ETF 罗盘演示数据 ----------
     结构与桌面端真实响应同形，但数值为演示用途；页面必须标注「演示数据」，
     不代表实时证据。真实证据请在桌面版/--serve 读取。 */
  const COMPASS_INDEX_DEMO = [
    ["000300", "沪深300", "sh000300", "510300", "沪深300ETF华泰柏瑞", 1068.79, 0.15, 0.05, 1],
    ["000016", "上证50", "sh000016", "510050", "上证50ETF华夏", 203.8, 0.15, 0.05, 1],
    ["000905", "中证500", "sh000905", "510500", "中证500ETF南方", 419.08, 0.15, 0.05, 1],
    ["399006", "创业板", "sz399006", "159915", "创业板ETF易方达", 650.43, 0.15, 0.05, 1],
    ["000688", "科创50", "sh000688", "588000", "科创50ETF华夏", 941.29, 0.15, 0.05, 1],
    ["H30269", "红利低波", "H30269（CSIndex 专用）", "563020", "红利低波ETF易方达", 124.48, 0.15, 0.05, 3],
  ];

  function compassRow(metric, group, availability, missingReason, licenseStatus) {
    return {
      metric, group, source: "csindex", dataset: "IndexPerf", field: "value", cadence: "daily",
      as_of: null, as_of_basis: "runtime", license: "CSIndex/新浪公开页（演示）",
      license_status: licenseStatus || "unverified", availability,
      pipeline: availability === "available" ? "wired" : "missing",
      missing_reason: missingReason || null, fallback: "none", sample_window: "—",
      tradable_basis: availability === "available" ? "index_attribution" : "unavailable",
      detail: "演示口径说明；真实证据请用桌面版读取。",
    };
  }

  function demoEtf(indexCode, fundCode, fundName, scaleYi, mgmt, custody) {
    return {
      fund_code: fundCode, fund_name: fundName, index_code: indexCode,
      scale_yi: scaleYi, scale_as_of: "2026-09-30", turnover_20d_yi: null,
      management_fee_pct: mgmt, custody_fee_pct: custody, tracking_error_annualized: null,
      dividend_note: "演示数据：分红备注略", source_url: "https://example.com/demo",
      verified_at: "2026-12-03", verified: true,
    };
  }

  function buildCompassReadiness() {
    return {
      rule_version: "shisui-compass-readiness/1",
      evidence_schema: "shisui-compass-evidence/1",
      evidence_checked_at: "2026-12-03",
      evidence_source: "网页演示快照（非实时）",
      evidence_license: "演示数据：真实许可状态未核对",
      index_code_verification: "演示数据：真实指数代码核对请用桌面版",
      scale_as_of: "2026-09-30",
      indices: COMPASS_INDEX_DEMO.map(([code, name, quote, fund, fundName, scale, mgmt, custody, altCount], indexNo) => ({
        index_id: code,
        index_name: name,
        index_code: code,
        index_quote_symbol: quote,
        evidence_index_name: name,
        selection: {
          status: "available",
          reason: null,
          representative: demoEtf(code, fund, fundName, scale, mgmt, custody),
          alternatives: Array.from({ length: altCount }, (_, i) => demoEtf(code, String(510000 + indexNo * 10 + i + 1), `演示备选 ETF ${indexNo + 1}-${i + 1}`, 100 - i * 10, 0.15, 0.05)),
          ranking_rule: "规模/流动性优先：净资产降序 → 20 日成交额降序 → 综合费率升序 → 跟踪误差升序 → 代码升序；缺失不得以 0 代替。",
          detail: `演示：按净资产规模选中 ${fund}（${fundName}）；备选 ${altCount} 只。`,
        },
        rows: [
          compassRow("index_pe", "valuation", "available", null),
          compassRow("index_pb", "valuation", "missing", "NO_PB_SERIES", "not_applicable"),
          compassRow("index_total_return", "index_quote", "missing", "NO_TOTAL_RETURN_SERIES"),
          compassRow("index_adjusted_price", "index_quote", "not_applicable", "INDEX_PRICE_NO_ADJUSTMENT", "not_applicable"),
          compassRow("etf_liquidity_20d", "etf_product", "missing", "NO_ETF_AMOUNT_HISTORY"),
          compassRow("etf_premium_discount", "etf_product", "missing", "ETF_PREMIUM_NOT_ASSEMBLED"),
        ],
      })),
      unavailable_metrics: [
        { metric: "index_weighted_roe", missing_reason: "NO_FUNDAMENTAL_WEIGHTS", detail: "演示：指数加权 ROE 无成份股权重/财务序列。" },
        { metric: "index_earnings_growth", missing_reason: "NO_FUNDAMENTAL_SERIES", detail: "演示：盈利增速无数据。" },
        { metric: "index_payout_ratio", missing_reason: "NO_DIVIDEND_PAYOUT_SERIES", detail: "演示：分红率无数据。" },
        { metric: "etf_shares_outstanding", missing_reason: "NO_ETF_SHARE_SERIES", detail: "演示：ETF 份额无数据。" },
        { metric: "etf_net_subscription", missing_reason: "NO_ETF_FLOW_SERIES", detail: "演示：净申购无数据。" },
        { metric: "market_pct_above_ma200", missing_reason: "NO_CONSTITUENT_BREADTH", detail: "演示：全市场宽度无数据。" },
      ],
      gaps: ["000300:index_pb:NO_PB_SERIES", "000300:etf_liquidity_20d:NO_ETF_AMOUNT_HISTORY"],
      notes: [
        "演示数据（非实时）：真实就绪矩阵请在桌面版读取。",
        "矩阵不产出阶段结论、评分、仓位或交易指令。",
        "缺失/不适用一律保持 missing，数值不补 0。",
      ],
    };
  }

  function buildCompassAssessment(indexCode) {
    const wanted = String(indexCode ?? "").trim();
    // 不回退：未知/空代码必须像真实命令一样报 FEATURE_UNKNOWN_INDEX，
    // 否则演示会把沪深300 的数据当成所选指数的数据缓存/展示。
    const meta = COMPASS_INDEX_DEMO.find(([code]) => code === wanted);
    if (!meta) throw `FEATURE_UNKNOWN_INDEX：${wanted || "（空）"}`;
    const [code, name, , fund, fundName] = meta;
    const asOf = TRADE_DATE;
    // 演示状态沿用真实数据的形态（2026-12-04）：创业板估值证据不足、上证50/科创50 估值偏高、
    // 红利低波趋势混合；其余 fair_hold / downtrend。label 字段照后端口径，展示文案以前端中性映射为准。
    const valuationState = code === "399006" ? "insufficient_data" : (code === "000016" || code === "000688") ? "overvalued" : "fair";
    const valuationLabel = { insufficient_data: "证据不足", overvalued: "高估", undervalued: "低估", deep_undervalued: "深度低估" }[valuationState] || "合理";
    const trendState = code === "H30269" ? "mixed" : "downtrend";
    return {
      rule_version: "shisui-compass-analysis/2",
      index_code: code,
      index_name: name,
      as_of: asOf,
      // S2 起后端返回独立评估截止日；演示与 as_of 相同，走「（评估日同数据日）」文案。
      eval_date: asOf,
      representative_etf: fund,
      price_basis: "unadjusted_price_only_no_dividends",
      blockers: [
        "PRICE_ONLY_UNADJUSTED_NO_DIVIDENDS",
        "TOTAL_RETURN_SERIES_MISSING",
        "ETF_FEES_MISSING",
        "TRACKING_AND_PREMIUM_MISSING",
        "TAXES_AND_SLIPPAGE_MISSING",
        "DIVIDENDS_MISSING",
        "BULL_BEAR_REGIMES_NOT_TESTED",
      ],
      conclusion_allowed: false,
      stage_conclusion: null,
      gaps: ["index_pb:NO_PB_SERIES", "etf_liquidity_20d:NO_ETF_AMOUNT_HISTORY", "index_weighted_roe:NO_FUNDAMENTAL_WEIGHTS"],
      assessment: {
        rule_version: "shisui-compass-analysis/2",
        index_code: code,
        as_of: asOf,
        state: valuationState,
        representative_etf: {
          fund_code: fund, fund_name: fundName, index_code: code, scale_yi: meta[5],
          scale_as_of: "2026-09-30", management_fee_pct: meta[6], custody_fee_pct: meta[7],
          verified_at: "2026-12-03", source_url: "https://example.com/demo",
        },
        valuation: {
          state: valuationState, label: valuationLabel, status: valuationState === "insufficient_data" ? "insufficient_sample" : "available", as_of: asOf,
          pe: 13.13, pb: null, pb_percentile: null, dividend_yield: 3, erp: 6.06,
          dy_spread: valuationState === "insufficient_data" ? null : 1.4,
          pe_percentile: valuationState === "insufficient_data" ? null : { pct: 0.6914, sample: 1212 },
          price_percentile: { pct: 0.567, sample: 2500 },
          confirmation: null, confirmation_detail: "处于合理估值区间且绝对回报未恶化；右侧趋势仅作背景观察（演示）。",
          evidence_ids: [`${code}:index_pe`, `${code}:index_dividend_yield`],
          missing: [{ evidence_id: `${code}:index_pb`, metric: "index_pb", reason: "NO_PB_SERIES" }]
            .concat(valuationState === "insufficient_data"
              ? [{ evidence_id: `${code}:index_pe_percentile`, metric: "index_pe_percentile", reason: "SAMPLE_INSUFFICIENT" }]
              : []),
          detail: valuationState === "insufficient_data"
            ? "演示：PE 分位样本不足，估值证据不足。"
            : "演示：30% < PE 分位 < 70%，估值处于合理区间。",
        },
        quality: {
          state: "insufficient_data", status: "missing", as_of: asOf, available: [],
          implied_roe_proxy: null,
          evidence_ids: [],
          missing: [
            { evidence_id: `${code}:index_weighted_roe`, metric: "index_weighted_roe", reason: "NO_FUNDAMENTAL_WEIGHTS" },
            { evidence_id: `${code}:index_earnings_growth`, metric: "index_earnings_growth", reason: "NO_FUNDAMENTAL_SERIES" },
            { evidence_id: `${code}:index_payout_ratio`, metric: "index_payout_ratio", reason: "NO_DIVIDEND_PAYOUT_SERIES" },
          ],
          detail: "演示：质量证据不足，不编分数。",
        },
        trend: {
          state: trendState, label: trendState === "mixed" ? "混合" : "下行", status: "available", as_of: asOf,
          role_note: "仅作背景观察，不参与估值定档",
          stagnation_warning: null,
          ma200: { close: 4005.79, ma200: 4566.42, samples: 2500 }, ma200_position: "below",
          macd_weekly: { dif: -178.12, dea: -133.3, hist: -89.62, bars_used: 526 },
          macd_monthly: { dif: 94.01, dea: 174.71, hist: -161.39, bars_used: 124 },
          volume_percentile: { pct: 0.402, sample: 250 }, volume_bucket: "中",
          evidence_ids: [],
          missing: [],
          detail: "演示：MA200=below；周线 MACD 柱=-89.6250；月线 MACD 柱=-161.3898；量能分位=0.40（中）。",
        },
        discipline: {
          status: "missing", as_of: asOf, horizon: null, risk_budget: null, planned_batches: null,
          triggers: [], counterfactual: null, review_date: null,
          missing_fields: ["horizon", "risk_budget", "planned_batches", "triggers", "counterfactual", "review_date"],
          invalid_fields: [], evidence_ids: [],
          missing: [],
          detail: "纪律字段由用户填写；系统不代填、不生成系统仓位比例。缺失字段保持 missing。",
        },
        product: {
          status: "available", as_of: asOf, etf_fee: Number(meta[6]) + Number(meta[7]), etf_scale: meta[5],
          etf_liquidity: null, etf_premium: null, etf_tracking_error: null,
          evidence_ids: [`${code}:etf_fee`, `${code}:etf_scale`],
          missing: [
            { evidence_id: `${code}:etf_liquidity_20d`, metric: "etf_liquidity_20d", reason: "NO_ETF_AMOUNT_HISTORY" },
            { evidence_id: `${code}:etf_premium_discount`, metric: "etf_premium_discount", reason: "ETF_PREMIUM_NOT_ASSEMBLED" },
            { evidence_id: `${code}:etf_tracking_error`, metric: "etf_tracking_error", reason: "ETF_TRACKING_NOT_ASSEMBLED" },
          ],
          detail: "演示：ETF 产品证据只展示，不参与估值/趋势状态。",
        },
        context: {
          status: "available", as_of: asOf, margin_balance: 15000.0,
          margin_pct_float: 2.42, margin_level: "中性 (2.0%-3.0%)",
          ah_premium: 132.5, valuation_scissors: 11.4, advance_decline: 0.55,
          evidence_ids: [], missing: [], detail: "演示：市场背景仅作观察。",
        },
        scenario: { id: valuationState, label: "演示情景观测", detail: "演示数据，不产出结论。" },
        transition: null,
        missing: [
          { evidence_id: `${code}:index_pb`, metric: "index_pb", reason: "NO_PB_SERIES" },
          { evidence_id: `${code}:index_weighted_roe`, metric: "index_weighted_roe", reason: "NO_FUNDAMENTAL_WEIGHTS" },
        ],
        evidence_ids: [`${code}:index_pe`],
        notes: ["演示数据（非实时）：真实四问证据请在桌面版读取。", "不产出策略结论、收益判断、目标价或买卖指令。"],
      },
    };
  }

  function buildCompassWalkforward() {
    return {
      status: "not_run",
      error_code: "NO_WALKFORWARD",
      rule_version: null,
      generated_at: null,
      price_basis: null,
      conclusion_allowed: false,
      stage_conclusion: null,
      index_count: 0,
      indices: [],
      global_gaps: [],
      notes: [],
      detail: "网页演示：尚未生成 walk-forward 报告；真实报告请在桌面版命令行生成。",
    };
  }

  root.ShisuiWebFixtures = {
    TRADE_DATE,
    demoHoldings,
    quoteFor,
    buildQuoteSnapshot,
    buildMarketSnapshot,
    buildSignals,
    buildPortfolioReview,
    buildEtfMetrics,
    buildQuotaCards,
    buildAppStatus,
    buildCompassReadiness,
    buildCompassAssessment,
    buildCompassWalkforward,
  };
})(typeof window !== "undefined" ? window : null);
