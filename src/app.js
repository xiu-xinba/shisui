/* ============================================================
   拾穗 · 市场通书工作台
   ============================================================ */
const inv = (cmd, args) => window.ShisuiBridge.invoke(cmd, args);
const $ = (s) => document.querySelector(s);
if (!window.ShisuiBridge) throw new Error("bridge.js 未加载");
const RUNTIME = window.ShisuiBridge.runtime;
const IS_DEMO = RUNTIME === "demo";
const IS_SERVE = RUNTIME === "serve";
const IS_TAURI = RUNTIME === "tauri";
document.documentElement.dataset.runtime = RUNTIME;
const HM = window.ShisuiHoldingsModel;
if (!HM) throw new Error("holdings-model.js 未加载");
const RM = window.ShisuiResearchModel;
if (!RM) throw new Error("research-model.js 未加载");
// 2026-12-16：浏览模式（serve/demo）对依赖本机文件/研报写盘的研报按钮统一禁用并标「仅桌面版」。
// 与 commands.rs 的 serve unsupported 列表一致；Tauri 三态均保持原可用行为。
const researchActionPolicy = (cmd) => RM.researchActionPolicy(RUNTIME, cmd);
const researchBlockedAttr = (cmd) => (researchActionPolicy(cmd).blocked ? ' aria-disabled="true" data-desktop-only="true" title="仅桌面版"' : "");
const actionAttrs = (cmd, normal = "") => (researchActionPolicy(cmd).blocked ? researchBlockedAttr(cmd) : normal);
const researchButtonLabel = (cmd, label) => (researchActionPolicy(cmd).blocked ? label + "（仅桌面版）" : label);
const VM = window.ShisuiViewGuard;
if (!VM) throw new Error("view-guard.js 未加载");
const AP = window.ShisuiAiProviders;
if (!AP) throw new Error("ai-providers-model.js 未加载");
const fmtPct = RM.fmtPct;
const icon = (name, cls) => `<svg class="ic${cls ? " " + cls : ""}" aria-hidden="true" focusable="false"><use href="#i-${name}"/></svg>`;

/* ---------- 主题 ---------- */
const CHART_TOKENS = {
  up: "--up", down: "--down", hold: "--orange", teal: "--teal", ringTrack: "--track-bg",
};
const C = {};
let themeName = "dark";
let densityName = "comfortable";
let motionName = "full";

function applyDisplayPrefs() {
  document.documentElement.dataset.density = densityName;
  document.documentElement.dataset.motion = motionName;
}

const state = {
  market: null,
  marketError: null,
  marketLoading: false,
  marketRefreshing: false,
  rows: [],
  holdingsLoaded: false,
  holdingsLoadState: "loading",
  holdingsError: null,
  // 后端返回的持仓内容修订（sha256:<hex> / sha256:absent）。null 表示当前后端
  // 仍是旧协议（serve 旧二进制），保存只能走兼容命令且无法检测跨窗口冲突。
  holdingsRevision: null,
  // 持仓数据版本：state.rows 每次被替换时递增；信号结果绑定版本，
  // 旧请求的结果不得覆盖新版本的数据。
  holdingsRev: 0,
  signals: [],
  signalsError: null,
  signalsRev: -1,
  signalsLoading: false,
  quoteSnapshot: null,
  quoteSnapshotRev: -1,
  quoteSnapshotKey: "",
  quotePromises: new Map(),
  refreshGen: 0,
  ocr: {
    kind: null,
    path: null,
    preview: [],
    lines: [],
    runId: 0,
    // 已提交的导入批次：整批替换时递增；旧批次（含图片异步读取）看到 id
    // 变化就不再回填，避免新图配旧行/旧勾选。
    batchId: 0,
    // 当前正在选择/解析/识别的类型；与已提交批次的 kind 分开，避免旧批次
    // 的 kind 把新一轮请求的状态文案带错。
    pendingKind: null,
    error: "",
    busy: false,
    source: null,
    as_of: null,
    as_of_known: false,
    file_modified: null,
  },
  idxPeriod: 245,
  idxChart: null,
  quotas: null,
  quotasAt: 0,
  appStatus: null,
  packStatus: null,
  packStatusLoading: false,
  packStatusError: null,
  packHealth: null,
  packHealthLoading: false,
  packHealthError: null,
  // 1.4.0c 罗盘：就绪矩阵/单指数四问/报告摘要/决策日志（仅 localStorage）。
  compass: {
    readiness: null,
    readinessLoading: false,
    readinessError: null,
    selected: "",
    assessment: null,
    assessmentLoading: false,
    assessmentError: null,
    // 请求代次：每次选择递增；只有代次匹配的响应才能写入当前选中的四问。
    assessmentSeq: 0,
    // 当前显示结果对应的抓取日（缓存按抓取日失效；as_of 只是数据日期，照常显示）。
    assessmentFetchedOn: "",
    // 键盘触发「重新读取」后按钮被读取态替换：渲染完把焦点还给重建的按钮。
    refocusReload: false,
    walkforward: null,
    walkforwardLoading: false,
    walkforwardError: null,
    log: null,
    // 会话内草稿（未保存输入）：只存内存，重建表单时回填，不写 localStorage。
    logDraft: null,
    // 校验未过的字段名：整页重建表单时保留 aria-invalid。
    logInvalidField: "",
    logMsg: "",
    logMsgTone: "",
  },
  settingsSection: "appearance",
  aiDirty: false,
  aiProviders: null,
  aiProvidersError: "",
  aiSelectedId: "",
  aiDraft: null,
  aiBusy: false,
  aiQuotaOpen: true,
  aiModelsByBase: {},
  themeMode: "dark",
  researchWorkbench: { scope: "market", snapshot: null, bundle: null, status: "", financial: null, metrics: null, financialText: "", financialFormat: "json", busy: false, seq: 0 },
  updateInfo: null,
  updateChecking: false,
  updateInstalling: false,
  updateError: null,
  updatePhase: "idle",
  updatePercent: 0,
  updateMessage: "",
  updatePrepared: null,
  closePref: null,
  closeChoiceOpen: false,
  holdingsSearch: "",
  holdingsSort: { key: "default", dir: "asc" },
  researchMode: "market",
  researchTab: "valuation",
  hs300: { loading: false, loaded: false, data: null, error: null, seq: 0, syncing: false, syncMsg: "" },
  sse50: { loading: false, loaded: false, data: null, error: null, seq: 0, importName: "", importText: "", preview: null, previewError: "", importMessage: "", importBusy: false, importing: false },
  overseas: { loading: false, loaded: false, data: null, error: null, seq: 0 },
  reportViewer: { list: [], listLoading: false, listError: null, selectedId: "", doc: null, docLoading: false, docError: null, viewMode: "advisor", listSeq: 0, docSeq: 0 },
  advisor: {
    loaded: false,
    loading: false,
    config: null,
    styles: [],
    engines: [],
    sessions: [],
    activeSessionId: "",
    messages: [],
    selectedStyleId: "",
    reportStream: null,
    chatStream: null,
    installStream: null,
    mobilePane: "report",
    attachedReportDate: "",
    engineBusyId: "",
    styleEditingId: "",
    settingsTab: "engines",
    selectedEngineId: "",
    selectedStyleKey: "",
    streamSubscribed: false,
  },
  detailCode: null,
  detailSheetOpen: false,
  sheetKind: null,
  panelChart: null,
  sheetChart: null,
};
let currentPage = "overview";

function updateThemeButton() {
  const btn = $("#btn-theme");
  if (!btn) return;
  const mode = state.themeMode;
  const iconName = themeName === "dark" ? "moon" : "sun";
  const tip = AP.themeTooltip(mode, themeName);
  btn.innerHTML = `${icon(iconName)}<span>主题</span>`;
  btn.title = tip;
  btn.setAttribute("aria-label", tip);
  btn.dataset.themeMode = mode;
}

/* ---------- 侧栏折叠 ---------- */
let railResizeTimer = null;
function applyRailState(value, persist = true) {
  const rail = value === "collapsed" ? "collapsed" : "expanded";
  const app = $("#app");
  if (app) app.dataset.rail = rail;
  const toggle = $("#rail-toggle");
  if (toggle) {
    toggle.setAttribute("aria-expanded", String(rail === "expanded"));
    toggle.setAttribute("aria-label", rail === "expanded" ? "折叠侧栏" : "展开侧栏");
  }
  if (persist) {
    try { localStorage.setItem("cm-rail", rail); } catch (e) {}
  }
  // 侧栏 216px↔56px 过渡结束后重算 ECharts 画布宽度，避免 ±160px 空白或溢出。
  requestAnimationFrame(resizeCharts);
  if (railResizeTimer) clearTimeout(railResizeTimer);
  railResizeTimer = setTimeout(() => {
    railResizeTimer = null;
    resizeCharts();
  }, 210);
}

/* 主题三态循环（深色 → 浅色 → 跟随系统），由侧栏图标按钮触发；
   「跟随系统」监听系统深浅变化即时切换。 */
let systemThemeWatcher = null;

function resolveSystemTheme() {
  return window.matchMedia?.("(prefers-color-scheme: light)")?.matches ? "light" : "dark";
}

function watchSystemTheme() {
  if (systemThemeWatcher || !window.matchMedia) return;
  const mq = window.matchMedia("(prefers-color-scheme: light)");
  const onChange = () => {
    let saved = null;
    try { saved = localStorage.getItem("cm-theme"); } catch (e) { return; }
    if (saved !== "system") return;
    applyTheme("system", false);
  };
  try {
    mq.addEventListener("change", onChange);
    systemThemeWatcher = { mq, onChange };
  } catch (e) {
    try {
      mq.addListener(onChange);
      systemThemeWatcher = { mq, onChange };
    } catch (e2) {}
  }
}

function applyTheme(name, rerender = true) {
  // "system"：跟随系统深浅（resolveSystemTheme 决定实际主题），存储保留 system。
  const resolved = name === "system" ? resolveSystemTheme() : name === "light" ? "light" : "dark";
  themeName = resolved;
  state.themeMode = name === "system" ? "system" : resolved;
  document.documentElement.dataset.theme = resolved;
  const theme = getComputedStyle(document.documentElement);
  for (const [key, token] of Object.entries(CHART_TOKENS)) {
    C[key] = theme.getPropertyValue(token).trim();
  }
  // 原生标题栏跟随主题；失败不影响前端换肤。不等待返回。
  inv("set_window_theme", { theme: resolved }).catch(() => {});
  try { localStorage.setItem("cm-theme", name === "system" ? "system" : resolved); } catch (e) {}
  updateThemeButton();
  if (!rerender) return;
  if (currentPage === "overview") renderOverview();
  else if (currentPage === "holdings") renderHoldings();
  else if (currentPage === "research") renderResearch();
  else if (currentPage === "compass") renderCompass();
  else if (currentPage === "report") renderReportPage();
  else if (currentPage === "advisor") renderAdvisorPage();
  else if (currentPage === "settings") renderSettings(state.settingsSection);
}

/* ---------- 基础工具 ---------- */
function esc(s) {
  return String(s ?? "").replace(/[&<>"']/g, (m) => ({
    "&": "&amp;",
    "<": "&lt;",
    ">": "&gt;",
    '"': "&quot;",
    "'": "&#39;",
  }[m]));
}
function finiteNumber(v) {
  if (v == null || typeof v === "boolean" || (typeof v === "string" && v.trim() === "")) return null;
  const n = Number(v);
  return Number.isFinite(n) ? n : null;
}
function setBusyButton(btn, busy) {
  if (!btn || !btn.isConnected) return;
  if (busy) {
    btn.setAttribute("aria-disabled", "true");
    btn.setAttribute("aria-busy", "true");
  } else {
    if (btn.hasAttribute && btn.hasAttribute("data-desktop-only")) btn.setAttribute("aria-disabled", "true");
    else btn.removeAttribute("aria-disabled");
    btn.removeAttribute("aria-busy");
  }
}
const busyAttrs = (busy) => (busy ? ' aria-disabled="true" aria-busy="true"' : "");

/** T3 渲染边界：只读槽位的唯一后台写入口；表单/焦点内/含可编辑控件时拒绝写入。 */
function writeReadOnlyHtml(el, html, onBeforeWrite) {
  if (!el) return false;
  // Node 测试的极简假 DOM 只有 innerHTML；真实浏览器必须过属性/控件/焦点守卫。
  if (typeof el.hasAttribute === "function") {
    const active = document.activeElement;
    const state = {
      markedReadOnly: el.hasAttribute("data-render-readonly"),
      markedForm: el.hasAttribute("data-render-form"),
      containsForm: !!(el.querySelector && el.querySelector("[data-render-form]")),
      containsEditable: !!(el.querySelector && el.querySelector('input, textarea, select, [contenteditable="true"]')),
      activeInside: !!(active && el.contains && el.contains(active)),
    };
    if (!VM.canRedrawReadOnly(state)) return false;
  }
  if (typeof onBeforeWrite === "function") onBeforeWrite();
  const scrollTop = el.scrollTop;
  const scrollLeft = el.scrollLeft;
  el.innerHTML = html;
  if (typeof scrollTop === "number") el.scrollTop = scrollTop;
  if (typeof scrollLeft === "number") el.scrollLeft = scrollLeft;
  return true;
}

/** 演示态页头 badge：每个内容页都显示，罗盘传入同名 badge 时去重。 */
function demoBadgeHtml() {
  return IS_DEMO ? `<span class="page-badge">演示数据</span>` : "";
}

function pageHead(title, { badge = "", description = "", actions = "", context = true } = {}) {
  const badges = [];
  if (IS_DEMO) badges.push("演示数据");
  if (badge && badge !== "演示数据") badges.push(badge);
  return `<header class="page-head">
    <div class="page-heading">
      <div class="page-title-row"><h1>${esc(title)}</h1>${badges.map((b) => `<span class="page-badge">${esc(b)}</span>`).join("")}</div>
      ${description ? `<p class="sub">${esc(description)}</p>` : ""}
    </div>
    ${actions ? `<div class="page-actions">${actions}</div>` : ""}
  </header>${context ? contextBarHtml() : ""}`;
}

/** 上下文栏来源：逐来源 source 去重；source_note 只作悬停注释，不冒充来源。 */
function marketProvenanceText() {
  const m = state.market;
  if (!m) return "未读取";
  const sources = Array.isArray(m.sources) ? m.sources : [];
  const names = [];
  for (const s of sources) {
    const name = String(s?.source ?? "").trim();
    if (name && !names.includes(name)) names.push(name);
  }
  if (!names.length) return "来源未标注";
  return names.length > 3 ? `${names.slice(0, 3).join(" · ")} 等 ${names.length} 项` : names.join(" · ");
}

function marketProvenanceTitle(text) {
  const note = String(state.market?.source_note ?? "").trim();
  return note && note !== text ? `${text} · ${note}` : text;
}

/** 数据模式：offline/mixed 附带 Pack as_of；其他模式不冒充 Pack。 */
function marketModeText() {
  const m = state.market;
  const mode = String(m?.data_mode ?? "").trim();
  if (!mode) return "";
  const label = RM.dataModeLabel(mode);
  return (mode === "offline" || mode === "mixed") && m?.pack_as_of
    ? `${label} · Pack as_of ${m.pack_as_of}`
    : label;
}

function contextBarHtml() {
  const date = state.market?.trade_date || "";
  const provenance = marketProvenanceText();
  const mode = marketModeText();
  const busy = state.marketLoading || state.marketRefreshing;
  return `<div class="context-bar" role="group" aria-label="数据上下文">
    <span class="ctx-date">数据 <b>${esc(date || (state.marketLoading ? "加载中…" : "未获取"))}</b>${state.marketLoading ? `<span class="ctx-loading">刷新中…</span>` : ""}</span>
    <span class="ctx-src" title="${esc(marketProvenanceTitle(provenance))}">${esc(provenance)}</span>
    <span class="ctx-mode"${mode ? "" : " hidden"}>${esc(mode)}</span>
    <span class="spacer"></span>
    <button type="button" class="btn btn-quiet btn-sm" data-retry-market${busyAttrs(busy)}>${icon("refresh")}刷新</button>
  </div>`;
}

function marketStatusModel() {
  return LM.pageStatus({
    market: state.market,
    marketError: state.marketError,
    marketLoading: state.marketLoading,
  });
}

// 只有真实存在的入口才渲染按钮；未知 action（如 retry-pack）不映射成别的入口。
const PAGE_STATUS_ACTION_ATTRS = {
  "retry-market": "data-retry-market",
  "open-data": "data-open-data",
};

function pageStatusHtml(status) {
  if (!status) return "";
  const busy = state.marketLoading || state.marketRefreshing;
  const actions = [status.primary, status.secondary].filter(Boolean).map((a) => {
    const attr = PAGE_STATUS_ACTION_ATTRS[a.action];
    if (!attr) return "";
    const busyAttr = a.action === "retry-market" ? busyAttrs(busy) : "";
    return `<button type="button" class="btn btn-quiet btn-sm" ${attr}${busyAttr}>${esc(a.label)}</button>`;
  }).join("");
  return `<div class="page-status ${status.kind}">
    <div class="page-status-main" role="status" aria-live="polite"><b>${esc(status.reason)}</b>${status.affected ? `<span>${esc(status.affected)}</span>` : ""}</div>
    ${actions ? `<div class="page-status-actions">${actions}</div>` : ""}
    ${status.details ? `<details><summary>技术细节</summary><pre>${esc(status.details)}</pre><div class="setting-actions"><button type="button" class="btn btn-ghost btn-sm" data-copy-status>复制诊断</button><span class="settings-status" data-copy-status-msg role="status" aria-live="polite"></span></div></details>` : ""}
  </div>`;
}

function ledgerMetrics(label, entries) {
  /* valueHtml：含 .unit 单位标记的 HTML 值（fmtWanH/fmtAmount 系，代码内生成，不经 esc）；
     value：纯文本值（走 esc）。两者二选一。tooltip：可选的悬停说明（如紧凑摘要隐藏的注释）。 */
  return `<dl class="ledger-metrics" aria-label="${esc(label)}">${entries.map(({ name, value, valueHtml, note, tone, tooltip }) => `
    <div class="ledger-metric"${tooltip ? ` title="${esc(tooltip)}"` : ""}>
      <dt>${esc(name)}</dt>
      <dd class="ledger-value num${tone ? ` ${tone}` : ""}">${valueHtml != null ? valueHtml : esc(value)}</dd>
      ${note ? `<dd class="ledger-note">${esc(note)}</dd>` : ""}
    </div>`).join("")}</dl>`;
}
const pctClass = (v) => (v > 0 ? "pos" : v < 0 ? "neg" : "");
const fmtWan = (v) => `${(v / 10000).toFixed(2)}万`;
/* HTML 上下文专用：单位「万」用 .unit 缩小（text 上下文用 fmtWan，见 pf-review-sub）。 */
const fmtWanH = (v) => `${(v / 10000).toFixed(2)}<span class="unit">万</span>`;
const fmtShares = (v) => {
  const n = Number(v);
  return n > 0 ? n.toLocaleString("zh-CN", { maximumFractionDigits: 2 }) : "—";
};
const chip = (text, tone) => `<span class="chip chip-${tone}">${esc(text)}</span>`;

function fmtAmount(yi) {
  return yi >= 10000
    ? `${(yi / 10000).toFixed(2)}<span class="unit">万亿</span>`
    : `${Math.round(yi)}<span class="unit">亿</span>`;
}

/** H3：原因码展示；后端未给原因码时才退回可读兜底文案。 */
function evidenceNoteText(code, fallback = "") {
  return RM.evidenceNote(code) || fallback;
}

/* ---------- 导航 ---------- */
const PAGE_META = {
  overview: { root: "工作台", title: "总览" },
  holdings: { root: "工作台", title: "持仓" },
  research: { root: "工作台", title: "研判" },
  compass: { root: "工作台", title: "罗盘" },
  report: { root: "工作台", title: "每日研判" },
  advisor: { root: "工作台", title: "私人投顾" },
  settings: { root: "系统", title: "设置" },
};
const SETTINGS_LABELS = Object.fromEntries(
  LM.SETTINGS_NAV_GROUPS.flatMap((g) => g.items.map((it) => [it.key, it.label])),
);
function settingsLabel(section) {
  return SETTINGS_LABELS[section] || SETTINGS_LABELS.appearance;
}

function needsAiLeaveConfirm() {
  return currentPage === "settings" && state.settingsSection === "ai" && state.aiDirty;
}

async function confirmLeaveAiDirty() {
  if (!needsAiLeaveConfirm()) return true;
  let ok = false;
  try {
    ok = await confirm("AI 配置尚未保存，放弃修改？");
  } catch (e) {
    return false; // 对话框异常时留在当前面板
  }
  if (ok) {
    discardAiDraft();
    // 主题按钮只在本地切换主题，不一定会重新渲染设置页；立即重绘让表单回显保存值。
    if (currentPage === "settings" && state.settingsSection === "ai") applyAiProvidersState({ forceEditor: true });
    return true;
  }
  return false;
}

function syncNavAria(page, section) {
  document.querySelectorAll(".nav-item[data-nav]").forEach((btn) => {
    if (btn.dataset.nav === page) btn.setAttribute("aria-current", "page");
    else btn.removeAttribute("aria-current");
  });
}

async function navigate(page, opts = {}) {
  if (!PAGE_META[page]) page = "overview";
  if (!SETTINGS_LABELS[state.settingsSection]) state.settingsSection = "appearance";
  const section = page === "settings"
    ? (SETTINGS_LABELS[opts.section] ? opts.section : state.settingsSection || "appearance")
    : state.settingsSection;

  // 点击当前页/当前分区：不重渲染，也不弹“放弃修改”。
  const researchMode = opts.researchMode === "market" ? "market" : state.researchMode;
  if (page === currentPage &&
      (page !== "settings" || section === state.settingsSection) &&
      (page !== "research" || researchMode === state.researchMode)) return;

  if (needsAiLeaveConfirm() && !(await confirmLeaveAiDirty())) return;

  currentPage = page;
  const appRoot = document.getElementById("app");
  if (appRoot) appRoot.dataset.page = page;
  if (page === "research") state.researchMode = researchMode;
  // 离开持仓页时收起非模态详情面板，避免后台残留内容（含侧栏图实例）。
  if (page !== "holdings" && state.detailCode != null) state.detailCode = null;
  if (page !== "holdings") {
    disposePanelChart();
    const dp = $("#detail-panel");
    if (dp) {
      dp.innerHTML = "";
      dp.hidden = true;
    }
  }
  if (page !== "research" && state.idxChart) {
    try { state.idxChart.dispose(); } catch (e) {}
    state.idxChart = null;
  }
  if (page === "settings") state.settingsSection = section;

  document.querySelectorAll(".nav-item").forEach((btn) => {
    btn.classList.toggle("active", btn.dataset.nav === page);
  });
  syncNavAria(page, section);
  document.querySelectorAll(".pane").forEach((p) =>
    p.classList.toggle("active", p.id === "tab-" + page));

  const meta = PAGE_META[page];
  $("#crumb-root").textContent = meta.root;
  $("#crumb-page").textContent = page === "settings" ? `设置 · ${settingsLabel(section)}` : meta.title;

  if (page === "overview") renderOverview();
  else if (page === "holdings") renderHoldings();
  else if (page === "research") renderResearch();
  else if (page === "compass") renderCompass();
  else if (page === "report") renderReportPage();
  else if (page === "advisor") renderAdvisorPage();
  else if (page === "settings") renderSettings(section);

  const pane = $("#tab-" + page);
  if (pane) pane.scrollTop = 0;
  requestAnimationFrame(resizeCharts);
}

document.addEventListener("click", (e) => {
  const nav = e.target.closest("[data-nav]");
  if (!nav) return;
  e.preventDefault();
  navigate(nav.dataset.nav, { section: nav.dataset.section, researchMode: nav.dataset.researchMode });
});

// 错误横幅里的重试按钮用事件委托，隐藏 pane 中的实例同样生效。
document.addEventListener("click", (e) => {
  const btn = e.target.closest("[data-retry-market]");
  if (btn) {
    e.preventDefault();
    if (state.marketLoading || state.marketRefreshing || btn.getAttribute("aria-disabled") === "true") return;
    refreshMarket();
  }
});

// 非 button 的 data-nav 卡片（如总览持仓信号）需要键盘入口。
document.addEventListener("keydown", (e) => {
  if (e.key !== "Enter" && e.key !== " ") return;
  const nav = e.target.closest?.("[data-nav]");
  if (!nav || nav.tagName === "BUTTON") return;
  e.preventDefault();
  navigate(nav.dataset.nav, { section: nav.dataset.section, researchMode: nav.dataset.researchMode });
});

/* ---------- 顶栏 / 状态 ---------- */
document.addEventListener("click", (e) => {
  if (e.target.closest("[data-open-data]")) {
    e.preventDefault();
    navigate("settings", { section: "data" });
  }
});

/** 诊断复制脱敏：遮蔽盘符（反斜杠与正斜杠）与 UNC 路径本身，保留同一行后面的错误说明。 */
function redactDiagnosticText(raw) {
  return String(raw ?? "").split(/\r?\n/).map((line) =>
    line
      .replace(/\\\\[^\r\n]*?(?=:\s|$)/g, "[本地路径]")
      .replace(/[A-Za-z]:[\\/][^\r\n]*?(?=:\s|$)/g, "[本地路径]")
  ).join("\n");
}

document.addEventListener("click", async (e) => {
  const btn = e.target.closest("[data-copy-status]");
  if (!btn) return;
  const box = btn.closest(".page-status");
  const raw = box?.querySelector("pre")?.textContent || "";
  const text = redactDiagnosticText(raw);
  const msg = box?.querySelector("[data-copy-status-msg]");
  try {
    await navigator.clipboard.writeText(text);
    if (msg) { msg.textContent = "已复制。"; msg.className = "settings-status ok"; }
  } catch (err) {
    if (msg) { msg.textContent = "剪贴板不可用，请手动选择文本。"; msg.className = "settings-status"; }
  }
});

$("#btn-update-badge")?.addEventListener("click", () => openUpdateSheet());

function setSideDate() {
  const iso = state.market?.trade_date || "";
  const d = new Date(iso + "T00:00:00");
  const valid = Number.isFinite(d.getTime()) && /^\d{4}-\d{2}-\d{2}$/.test(iso) &&
    d.getDate() === Number(iso.slice(8));
  const y = $("#side-date-year"), day = $("#side-date-day"), mon = $("#side-date-month"), w = $("#side-date-week");
  if (y) y.textContent = valid ? String(d.getFullYear()) + "年" : "行情日期";
  if (mon) mon.textContent = valid ? (d.getMonth() + 1) + "月" : "";
  if (day) day.textContent = valid ? String(d.getDate()).padStart(2, "0") + "日" : "";
  if (w) w.textContent = valid ? ["周日", "周一", "周二", "周三", "周四", "周五", "周六"][d.getDay()] : "未获取";
}

function setStatus() {
  setSideDate();
  const dateText = `数据 <b>${esc(state.market?.trade_date || (state.marketLoading ? "加载中…" : "未获取"))}</b>${state.marketLoading ? `<span class="ctx-loading">刷新中…</span>` : ""}`;
  const provenance = marketProvenanceText();
  const provenanceTitle = marketProvenanceTitle(provenance);
  const mode = marketModeText();
  document.querySelectorAll(".context-bar .ctx-date").forEach((d) => { d.innerHTML = dateText; });
  document.querySelectorAll(".context-bar .ctx-src").forEach((s) => {
    s.textContent = provenance;
    s.title = provenanceTitle;
  });
  document.querySelectorAll(".context-bar .ctx-mode").forEach((s) => {
    s.textContent = mode;
    s.hidden = !mode;
  });
  // 罗盘页只局部更新健康条；页级状态也要跟着行情状态走，否则失败/恢复后仍显示旧状态。
  const compassStatus = $("#compass-page-status");
  if (compassStatus && compassStatus.isConnected) compassStatus.innerHTML = pageStatusHtml(marketStatusModel());
}

function syncRetryMarketButtons(busy = state.marketLoading || state.marketRefreshing) {
  document.querySelectorAll("[data-retry-market]").forEach((b) => setBusyButton(b, busy));
}

/* ---------- 行情加载 ---------- */
async function loadMarket(force = false) {
  if (state.marketLoading) return;
  state.marketLoading = true;
  syncRetryMarketButtons(true);
  setStatus();

  // 无旧数据时先把 loading 页顶上去；有旧数据则保持原样，避免闪白。
  if (!state.market) {
    if (currentPage === "overview") renderOverview();
    // 研报工作台是表单区：行情加载骨架不得重绘它。
    else if (currentPage === "research" && state.researchMode === "market") renderResearch();
  }

  try {
    // force=true：只清「今日」缓存并重新抓取；历史日期缓存保留，
    // 抓取失败时后端仍能回退到旧数据（刷新 ≠ 清空全部缓存）。
    state.market = await inv("fetch_market", force ? { force: true } : undefined);
    state.marketError = null;
  } catch (e) {
    state.marketError = String(e);
    // 不覆盖 state.market：旧数据保留，横幅标明“当前显示上次数据”。
    if (!IS_DEMO) {
      // 无旧数据时仍能读取 Pack 状态，用于“未初始化/必需数据不可用”提示。
      try {
        await refreshPackStatus();
      } catch (packError) {
        state.packStatusError = String(packError);
      }
    }
  } finally {
    state.marketLoading = false;
    setStatus();
    if (currentPage === "overview") renderOverview();
    else if (currentPage === "research") refreshResearchReadOnly();
    else if (currentPage === "holdings") refreshHoldingsReadOnly({ review: true });
    // 每日研判页不依赖行情快照刷新表单，不由后台重建。
    // 罗盘页只更新健康条（data_mode 随新快照变化），不重建页面以免冲掉表单草稿。
    else if (currentPage === "compass") renderCompassHealth();
    // 模型设置：行情后台完成最多刷新只读档案清单/额度按钮，不碰 AI 编辑表单与草稿。
    else if (currentPage === "settings" && state.settingsSection === "ai") refreshAiSettingsReadOnly();
    syncRetryMarketButtons();
  }
}

async function refreshMarket() {
  if (state.marketLoading || state.marketRefreshing) return;
  state.marketRefreshing = true;
  syncRetryMarketButtons(true);
  state.refreshGen += 1;
  try {
    await Promise.all([loadMarket(true), computeSignals(), refreshCompassFromTopBar()]);
  } finally {
    state.marketRefreshing = false;
    syncRetryMarketButtons();
  }
}

/* ---------- 总览 ---------- */
/* 阅读主线（D2）：页面与数据日期 → 组合概览 → 需要关注的持仓 →
   市场快照与风险 → 研判依据与入口 → 口径说明。不伪造数据：
   持仓市值≠总资产、浮动盈亏仅可计算部分、信号评分不是胜率。 */
const OVERVIEW_FOCUS_LIMIT = 4;

/** P1.7b：data_mode 与本地 Pack 来源逐项展示；offline 不冒充在线。 */
function dataModeHtml(m) {
  const mode = String(m?.data_mode || "").trim();
  if (!mode) return "";
  const packId = m?.pack_id || null;
  const packAsOf = m?.pack_as_of || null;
  const packPart = (mode === "offline" || mode === "mixed") && (packId || packAsOf)
    ? ` · 本地 Pack ${esc(packId || "—")}${packAsOf ? `（as_of ${esc(packAsOf)}）` : ""}`
    : "";
  return `<div class="rs-kv data-mode"><span class="k">数据模式</span><span class="v">${esc(RM.dataModeLabel(mode))}${packPart}</span></div>`;
}

/** B2 + P1.7b：逐数据源日期/origin/缓存回退/来源；缓存抓取日与数据日分开。 */
function dataSourcesHtml(m) {
  const list = Array.isArray(m?.sources) ? m.sources : [];
  const modeLine = dataModeHtml(m);
  if (!list.length) return modeLine;
  const rows = list.map((s) => {
    const dataDate = s.data_date ? `数据日期 ${esc(s.data_date)}` : "数据日期未知";
    const origin = RM.originLabel(s.origin);
    const originPart = origin ? ` · ${esc(origin)}` : "";
    const cacheDate = s.cache_date ? ` · 缓存日期 ${esc(s.cache_date)}` : "";
    // KLINE_INCOMPLETE → 「主源不完整/备源不足（target… latest…）」；真实缓存回退仍是「回退缓存」。
    const note = RM.sourceNote(s);
    const notePart = note ? ` · ${esc(note)}` : "";
    return `<div class="rs-kv"><span class="k">${esc(s.label || s.key)}</span><span class="v">${dataDate}${originPart}${cacheDate}${notePart} · ${esc(s.source || "—")}</span></div>`;
  }).join("");
  return `${modeLine}<details class="raw source-details"><summary>数据来源与日期（${list.length} 项；缓存抓取日 ≠ 数据日期）</summary><div class="source-list">${rows}</div></details>`;
}

function overviewFocusHtml(focusShown, focusHidden, emptyText) {
  return `<div class="ov-focus-list">
    ${focusShown.length ? focusShown.map((f) => `
      <button type="button" class="ov-focus ${f.tone}" data-focus-code="${esc(f.code)}"
        aria-label="打开 ${esc(f.name)}（${esc(f.code)}）详情">
        <span class="ov-focus-name">${esc(f.name)}<span class="ov-signal-code">${esc(f.code)}</span></span>
        <span class="ov-focus-right">${f.right}${f.note ? `<span class="ov-focus-note">${esc(f.note)}</span>` : ""}</span>
      </button>`).join("")
    : `<div class="ov-empty">${esc(emptyText)}</div>`}
    ${focusHidden > 0 ? `<button type="button" class="btn btn-quiet btn-sm" data-nav="holdings">在持仓查看其余 ${focusHidden} 项 ${icon("chevron")}</button>` : ""}
  </div>`;
}

function overviewUnavailableHtml(status) {
  const focusShown = state.rows.slice(0, OVERVIEW_FOCUS_LIMIT);
  const focusHidden = state.rows.length - focusShown.length;
  const busy = state.marketLoading || state.marketRefreshing;
  const rows = focusShown.map((r) => {
    const costNum = finiteNumber(r.cost);
    const sharesOk = Number.isFinite(Number(r.shares)) && Number(r.shares) > 0;
    const name = r.name || r.code;
    return `<button type="button" class="ov-focus" data-focus-code="${esc(r.code)}"
      aria-label="打开 ${esc(name)}（${esc(r.code)}）详情">
    <span class="ov-focus-name">${esc(name)}<span class="ov-signal-code">${esc(r.code)}</span></span>
    <span class="ov-focus-right"><span class="ov-focus-note">成本 ${costNum !== null ? costNum.toFixed(3) : "—"} · 份额 ${sharesOk ? fmtShares(r.shares) : "—"}</span></span>
  </button>`;
  }).join("");
  return `${pageHead("总览", { context: true })}
    ${pageStatusHtml(status)}
    <section class="overview-ledger">
      <div class="section-head"><h2>组合概览</h2><span class="section-meta">${state.rows.length} 只持仓 · 本地数据</span></div>
      <dl class="ledger-metrics is-unavailable">
        <div class="ledger-metric"><dt>持仓市值</dt><dd class="ledger-value">—</dd><dd class="ledger-note">行情不可用，仍显示本地成本</dd></div>
        <div class="ledger-metric"><dt>可计算浮盈</dt><dd class="ledger-value">—</dd><dd class="ledger-note">需要有效报价</dd></div>
        <div class="ledger-metric"><dt>技术观察</dt><dd class="ledger-value">—</dd><dd class="ledger-note">行情不可用</dd></div>
      </dl>
    </section>
    <div class="overview-work">
      <section class="ov-card">
        <div class="section-head"><h2>持仓关注</h2><span class="section-meta">本地持仓</span></div>
        <div class="ov-focus-list">
          ${rows || `<div class="ov-empty">还没有持仓。行情恢复后可继续添加或导入。</div>`}
          ${focusHidden > 0 ? `<button type="button" class="btn btn-quiet btn-sm" data-nav="holdings">在持仓查看其余 ${focusHidden} 项 ${icon("chevron")}</button>` : ""}
        </div>
      </section>
      <section class="ov-card ov-market-empty">
        <div class="section-head"><h2>市场证据</h2></div>
        <div class="ov-empty">行情尚未读取成功，市场温度、量能、估值与结构证据暂不可用。</div>
        <div class="ov-actions">
          <button type="button" class="btn btn-primary btn-sm" data-retry-market${busyAttrs(busy)}>重试行情</button>
          <button type="button" class="btn btn-ghost btn-sm" data-open-data>数据与缓存</button>
        </div>
      </section>
    </div>`;
}

function renderOverview() {
  const pane = $("#tab-overview");
  if (!pane) return;
  if (state.holdingsLoadState === "loading" && !state.rows.length) {
    pane.innerHTML = `
      <div class="page-head"><div class="page-title-row"><h1>总览</h1>${demoBadgeHtml()}</div></div>
      <div class="rs-card"><span class="spinner on"></span> 正在读取持仓…</div>
      <div class="rs-note">持仓读取完成前不显示空仓结论，也不允许保存。</div>`;
    return;
  }
  if (state.holdingsLoadState === "error") {
    const marketNote = state.marketError && !state.marketLoading
      ? `<div class="rs-note err">行情也读取失败：${esc(state.marketError)}</div>`
      : "";
    pane.innerHTML = `
      <div class="page-head"><div class="page-title-row"><h1>总览</h1>${demoBadgeHtml()}</div></div>
      <div class="rs-card error" style="white-space:pre-wrap">${esc(state.holdingsError || "持仓读取失败")}</div>
      ${marketNote}
      <div class="rs-note">读取成功前不会允许添加、导入或保存，避免覆盖磁盘。</div>
      <div class="page-actions" style="margin-top:14px"><button class="btn btn-primary btn-sm" id="btn-overview-retry">重新读取持仓</button></div>`;
    $("#btn-overview-retry")?.addEventListener("click", loadHoldings);
    return;
  }
  if (!state.market) {
    if (state.marketError && !state.marketLoading) {
      pane.innerHTML = overviewUnavailableHtml(marketStatusModel());
      pane.querySelectorAll("[data-focus-code]").forEach((b) => {
        b.addEventListener("click", () => openHoldingDetailByCode(b.dataset.focusCode));
      });
    } else {
      pane.innerHTML = `${pageHead("总览")}${pageStatusHtml(marketStatusModel())}
        <div class="rs-card" role="status"><span class="spinner on"></span> 正在拉取行情数据…</div>`;
    }
    return;
  }
  const m = state.market;
  const model = RM.researchModel(state.market);
  // A3：现行持仓结论只从有效信号入口取数；版本不一致时为空并显示等待状态。
  const signalView = RM.effectiveSignals(state.signals, state.signalsRev, state.holdingsRev);
  const effectiveSignals = signalView.signals;
  const stats = RM.portfolioStats(state.rows, effectiveSignals);
  const failedSignals = effectiveSignals.filter((v) => !v.tech);
  const firstSignalError = failedSignals.find((v) => v.error)?.error || "";
  const signalFailure = state.signalsError
    ? `技术观察计算失败：${state.signalsError}`
    : failedSignals.length
      ? `${failedSignals.length} 只持仓未能生成技术观察${firstSignalError ? `（${firstSignalError}）` : ""}`
      : "";
  const signalStatus = state.signalsLoading
    ? "正在计算技术观察…"
    : signalView.stale
      ? "持仓已变化，技术观察待更新；当前不展示旧指标。"
      : "";
  const temp = finiteNumber(m.temperature);
  const tempTone = temp !== null && temp > 70 ? "hot" : temp !== null && temp >= 30 ? "warm" : "";
  // H3：缺失/过期都来自后端逐项标记；全局“部分数据为旧缓存”提示不得反过来
  // 把单条证据当可用。stale 数值一律不展示，也不画温度条。
  const ev = RM.marketEvidence(m);
  const tempUnavailable = ev.temperature.unavailable || temp === null;
  const volPctNum = finiteNumber(m.vol_pct);
  const volumeUnavailable = ev.volume.unavailable;
  const amountNum = finiteNumber(m.amount_yi);
  const amountUnavailable = ev.amount.unavailable || amountNum === null;
  const breadthUnavailable = ev.breadth.unavailable;
  const hsPriceNum = finiteNumber(m.last_price);
  const hs300PriceUnavailable = ev.hs300Price.unavailable || hsPriceNum === null;
  const hsPctNum = finiteNumber(m.last_pct);
  const hs300PctUnavailable = ev.hs300Pct.unavailable || hsPctNum === null;
  const peRows = model.peRows;
  const risks = m.risks || [];
  const marketDate = m.trade_date || "";
  const cov = stats.coverage;
  // 风险规则恢复为市场关键证据卡内的一条紧凑行：最多 2 项、单行省略，完整内容进 title。
  const riskShown = risks.slice(0, 2);
  const riskRest = risks.length - riskShown.length;
  const riskText = risks.length
    ? `${riskShown.map((r) => `【${r.level || "风险"}】${r.text || ""}`).join(" ")}${riskRest > 0 ? ` · 其余 ${riskRest} 项` : ""}`
    : "各风险规则均未触发，市场处于常规波动区间。";
  const riskTitle = risks.length
    ? risks.map((r) => `【${r.level || "风险"}】${r.text || ""}`).join("\n")
    : riskText;

  // 关注列表：数据失败 > 行情过期 > 技术语气偏离（偏强/偏弱），封顶展示。
  const focusItems = [];
  for (const v of failedSignals) {
    focusItems.push({
      code: v.holding.code,
      name: v.holding.name || v.holding.code,
      right: `<span class="verdict hold" title="${esc(v.error || "数据错误")}">数据错误</span>`,
      note: "",
      tone: "err",
    });
  }
  const staleRows = effectiveSignals.filter((v) => v.tech && Array.isArray(v.dates) &&
    v.dates.length > 0 && marketDate && v.dates[v.dates.length - 1] < marketDate);
  for (const v of staleRows) {
    const s = v.tech;
    focusItems.push({
      code: v.holding.code,
      name: s.name || v.holding.code,
      right: `<span class="verdict ${RM.toneClass(s.tone)}">${RM.toneLabel(s.tone)}</span>`,
      note: `行情截至 ${v.dates[v.dates.length - 1]}，早于市场日期 ${marketDate}`,
      tone: "warn",
    });
  }
  const notableTech = effectiveSignals
    .filter((v) => v.tech && v.tech.tone !== "neutral")
    .slice(0, OVERVIEW_FOCUS_LIMIT);
  for (const v of notableTech) {
    const s = v.tech;
    focusItems.push({
      code: v.holding.code,
      name: s.name || v.holding.code,
      right: `<span class="verdict ${RM.toneClass(s.tone)}">${RM.toneLabel(s.tone)}</span>`,
      note: "",
      tone: "",
    });
  }
  const focusByCode = new Map();
  for (const item of focusItems) {
    if (!focusByCode.has(item.code)) focusByCode.set(item.code, item);
  }
  const uniqueFocus = [...focusByCode.values()];
  const focusShown = uniqueFocus.slice(0, OVERVIEW_FOCUS_LIMIT);
  const focusHidden = uniqueFocus.length - focusShown.length;
  const emptyFocusText = !state.holdingsLoaded && !state.rows.length
    ? "正在读取持仓…"
    : !state.rows.length
    ? "还没有持仓。添加持仓后，这里会列出需要关注的事项。"
    : signalView.stale
    ? "持仓刚有变化，技术观察还在更新；可以稍等或刷新后再看，暂不下结论。"
    : state.signalsLoading
    ? "技术观察正在计算；可以稍等，或点右上角刷新。"
    : cov.observed < state.rows.length
      ? `部分持仓的技术观察还不完整（${cov.observed}/${state.rows.length}）；可以刷新后再看，暂不下结论。`
      : "暂无需要关注的事项：技术观察已覆盖全部持仓，可以继续观察或刷新行情。";

  const coverageNote = `${stats.pnlCount} 只可计算 · 缺成本 ${stats.missingCost} · 成本不可用 ${stats.costNotUsable || 0} · 缺价 ${stats.missingPrice}`;
  const advNum = finiteNumber(m.adv);
  const decNum = finiteNumber(m.dec);
  const breadthCount = advNum !== null && decNum !== null ? advNum + decNum : null;
  const breadthReasonText = evidenceNoteText(ev.breadth.reason, "涨跌家数不可用");
  const breadthNote = breadthUnavailable
    ? ` · ${breadthReasonText}`
    : breadthCount !== null && breadthCount > 0
      ? ` · 上涨占比 ${(advNum / breadthCount * 100).toFixed(0)}%`
      : " · 涨跌家数缺失";
  const temperatureReasonText = evidenceNoteText(ev.temperature.reason, "行情数据缺失");
  const breadthReasonAlreadyShown = breadthUnavailable &&
    String(ev.temperature.reason || "").includes(String(ev.breadth.reason || ""));
  const temperatureSub = tempUnavailable
    ? `— · ${temperatureReasonText}${breadthUnavailable && !breadthReasonAlreadyShown ? ` · ${breadthReasonText}` : ""}`
    : `${m.band ?? ""}${breadthNote}`;
  const hs300Notes = [];
  if (hs300PriceUnavailable) {
    hs300Notes.push(evidenceNoteText(ev.hs300Price.reason, "行情数据缺失"));
  } else {
    hs300Notes.push(finiteNumber(model.hsRet60) !== null ? `60日 ${fmtPct(model.hsRet60)}` : "60日数据不足");
  }
  if (hs300PctUnavailable) {
    hs300Notes.push(evidenceNoteText(ev.hs300Pct.reason, "涨跌幅不可用"));
  }
  const amountNote = amountUnavailable
    ? evidenceNoteText(ev.amount.reason, "两市成交额不可用")
    : `量能 120 日分位 ${volumeUnavailable || volPctNum === null ? "—" : `${(volPctNum * 100).toFixed(0)}%`}`;
  const volumeNote = volumeUnavailable
    ? ` · ${evidenceNoteText(ev.volume.reason, "量能不可用")}`
    : "";
  const spreadNum = finiteNumber(model.spread);
  const marginPct = finiteNumber(model.margin?.pct_float);
  const etfVolNum = finiteNumber(model.etfVol);

  pane.innerHTML = `
    ${pageHead("总览", { badge: `${m.band || "档位未知"}`, actions: `<button type="button" class="btn btn-ghost" data-nav="holdings">${state.rows.length ? "查看持仓" : "添加持仓"} ${icon("chevron")}</button>` })}
    ${pageStatusHtml(marketStatusModel())}

    <section class="overview-ledger" aria-labelledby="ov-portfolio-title">
      <div class="section-head"><h2 id="ov-portfolio-title">组合概览</h2><span class="section-meta">${state.rows.length} 只持仓</span></div>
      ${ledgerMetrics("组合指标", [
        { name: "持仓市值", valueHtml: stats.hasPrice ? fmtWanH(stats.mv) : null, value: "—", note: "按有报价的持仓统计" },
        {
          name: "可计算浮盈",
          valueHtml: stats.pnlCount > 0 ? (stats.pnl >= 0 ? "+" : "") + fmtWanH(stats.pnl) : null,
          value: "—",
          note: stats.pnlCount > 0
            ? `${stats.pnlPct !== null ? fmtPct(stats.pnlPct) : "—"} · ${coverageNote}`
            : coverageNote,
          tone: stats.pnlCount > 0 ? (stats.pnl >= 0 ? "pos" : "neg") : "",
        },
        { name: "技术观察", value: `${cov.observed} / ${state.rows.length}`, note: `偏强 ${cov.strong} · 中性 ${cov.neutral} · 偏弱 ${cov.weak}` },
      ])}
      ${signalFailure || signalStatus ? `<p class="overview-notice" role="status">${esc(signalFailure || signalStatus)}</p>` : ""}
    </section>

    <div class="overview-work">
      <section class="ov-card overview-attention" aria-labelledby="ov-focus-title">
        <div class="section-head"><h2 id="ov-focus-title">持仓关注</h2><span class="section-meta">${uniqueFocus.length ? `${uniqueFocus.length} 项` : ""}</span></div>
        ${overviewFocusHtml(focusShown, focusHidden, emptyFocusText)}
      </section>
      <section class="ov-card ov-market-brief" aria-labelledby="ov-market-title">
        <div class="section-head"><h2 id="ov-market-title">市场关键证据</h2><span class="section-meta">${esc(m.trade_date || "日期未知")}</span></div>
        <div class="ov-kv"><span>市场温度</span><b class="num">${tempUnavailable ? "—" : `${temp.toFixed(1)} / 100`}</b><span class="ov-kv-sub">${esc(temperatureSub)}</span></div>
        <div class="ov-kv"><span>沪深300</span><b class="num">${hs300PriceUnavailable ? "—" : `${hsPriceNum.toFixed(2)} <span class="${hs300PctUnavailable ? "" : pctClass(hsPctNum)}">${hs300PctUnavailable ? "—" : fmtPct(hsPctNum)}</span>`}</b><span class="ov-kv-sub">${esc(hs300Notes.join(" · "))}</span></div>
        <div class="ov-kv"><span>两市成交额</span><b class="num">${amountUnavailable ? "—" : fmtAmount(amountNum)}</b><span class="ov-kv-sub">${esc(amountNote)}${esc(volumeNote)}</span></div>
        <div class="ov-kv"><span>结构分化</span><b class="num">${spreadNum === null ? "—" : `${(spreadNum * 100).toFixed(1)}<span class="unit">个百分点</span>`}</b><span class="ov-kv-sub">上证50 − 创业板50 · 20日</span></div>
        <div class="ov-kv"><span>两融 / ETF</span><b class="num">${marginPct !== null ? marginPct.toFixed(2) + "%" : "—"} / ${etfVolNum !== null ? (etfVolNum * 100).toFixed(0) + "%" : "—"}</b><span class="ov-kv-sub">融资余额占流通市值${model.margin?.as_of ? ` · 截至 ${esc(model.margin.as_of)}` : ""}</span></div>
        <div class="ov-risk-line${risks.length ? " warn" : ""}" title="${esc(riskTitle)}">${esc(riskText)}</div>
      </section>
    </div>

    <section class="ov-card ov-conclusion" aria-labelledby="ov-evidence-title">
      <div class="section-head"><h2 id="ov-evidence-title">市场证据</h2>${chip(model.badge, badgeToneOf(model.badge))}</div>
      <p class="ov-verdict">${esc(model.summary)}</p>
      ${model.conflicts.map((c) => `<div class="ov-risk warn">${esc(c)}</div>`).join("")}
      <div class="ov-pe-block">${peRows.length ? `<div class="ov-pe-row ov-pe-head" aria-hidden="true"><span>指数</span><span>PE</span><span>历史分位</span><span>分位与分档</span></div>${peRows.map((p) => peEvidenceRow(p)).join("")}` : `<div class="ov-empty">PE 证据不可用（价值研判模块未运行或数据缺失）；点位分位仅作价格背景。</div>`}</div>
      <div class="ov-actions">
        <button class="btn btn-primary btn-sm" data-nav="research" data-research-mode="market">查看完整研判</button>
        <button class="btn btn-ghost btn-sm" id="ov-ai">${icon("sparkle")}AI 解读</button>
      </div>
    </section>

    <details class="overview-sources"><summary>口径与数据来源</summary><p class="rs-note">持仓市值仅含有报价的持仓，浮动盈亏还需要有效成本。技术观察与估值、情绪证据独立展示。</p>${dataSourcesHtml(m)}</details>`;

  $("#ov-ai")?.addEventListener("click", openAiReview);
  pane.querySelectorAll("[data-focus-code]").forEach((button) => {
    button.addEventListener("click", () => openHoldingDetailByCode(button.dataset.focusCode));
  });
}

/** 徽标配色：只由情绪/量能文案决定，不夹带估值断言。 */
function badgeToneOf(badge) {
  if (badge.includes("偏热")) return "red";
  if (badge.includes("冰点")) return "teal";
  return "hold";
}

/** PE 证据行共享渲染（总览与研判页共用，避免转义与边界校验分叉）。 */
function renderPeEvidenceRow(p, { isResearch = false } = {}) {
  const rowClass = isResearch ? "rs-pe-row" : "ov-pe-row";
  const trackClass = isResearch ? "rs-pe-track" : "ov-pe-track";
  const pe = finiteNumber(p?.pe);
  const pct = finiteNumber(p?.pct);
  if (p?.status === "available" && pct !== null && pe !== null) {
    const tone = pct <= 0.3 ? "" : pct >= 0.7 ? "hot" : "warm";
    const color = pct <= 0.3 ? C.teal : pct >= 0.7 ? C.up : C.hold;
    const widthPct = Math.max(0, Math.min(100, pct * 100)).toFixed(0);
    return `<div class="${rowClass}">
      <span class="ov-pe-name">${esc(p.name)}</span>
      <span class="ov-pe-val">${pe.toFixed(1)}</span>
      <span class="${trackClass} ${tone}"><i style="width:${widthPct}%"></i></span>
      <span class="ov-pe-pct single" style="color:${color}">${(pct * 100).toFixed(0)}% · ${esc(p.band || "")}</span>
    </div>`;
  }
  const sample = finiteNumber(p?.sample);
  const sampleText = sample !== null ? String(sample) : "—";
  const why = isResearch
    ? ({
        stale: `过期（截至 ${esc(p?.as_of || "—")}）`,
        insufficient_sample: `样本不足（${sampleText}/500）`,
        missing: "数据缺失",
      }[p?.status] || "未知")
    : ({
        stale: `数据过期（截至 ${esc(p?.as_of || "—")}，不出分档）`,
        insufficient_sample: `样本不足（${sampleText}/500），未知`,
        missing: "数据缺失，未知",
      }[p?.status] || "未知");
  const tail = isResearch
    ? `${why} · ${esc(RM.statusLabel(p?.status))} · ${esc(p?.reason)}`
    : why;
  return `<div class="${rowClass}">
    <span class="ov-pe-name">${esc(p?.name)}</span>
    <span class="ov-pe-val">${pe !== null ? pe.toFixed(1) : "—"}</span>
    <span class="${trackClass}"><i style="width:0%"></i></span>
    <span class="ov-pe-pct">${tail}</span>
  </div>`;
}

/** PE 证据行（可用=色条；过期/样本不足/缺失=状态说明，不出分档色）。 */
function peEvidenceRow(p) {
  return renderPeEvidenceRow(p, { isResearch: false });
}

/* ---------- 持仓 ---------- */
/** 旧 --serve 二进制没有 A-1 命令；只有明确的“未知命令”才回退旧协议。 */
function isRevisionCommandUnavailable(error, cmd) {
  const text = String(error ?? "");
  return text.includes(cmd) &&
    (text.includes("未知命令") || text.includes("暂不支持") ||
     text.includes("unknown command") || text.includes("not found"));
}

let holdingsLoadPromise = null;

function loadHoldings() {
  // 并发调用复用同一在途 Promise；首次未加载或失败重读时先标 loading，已有持仓（冲突重读）
  // 等队列出队真正读取时再置 loading，避免阻塞排在前面的保存操作。
  if (holdingsLoadPromise) return holdingsLoadPromise;
  if (!state.holdingsLoaded || state.holdingsLoadState === "error") {
    state.holdingsLoadState = "loading";
    state.holdingsError = null;
  }
  holdingsLoadPromise = (async () => {
    try {
      await commitHoldings(async () => {
        state.holdingsLoadState = "loading";
        state.holdingsError = null;
        try {
          const loaded = await inv("load_holdings_state");
          if (!loaded || !Array.isArray(loaded.holdings) || typeof loaded.revision !== "string") {
            throw new Error("load_holdings_state 返回格式异常");
          }
          return {
            rows: loaded.holdings.map(normHolding),
            revision: loaded.revision,
          };
        } catch (e) {
          if (!isRevisionCommandUnavailable(e, "load_holdings_state")) throw e;
          // 兼容旧本地服务二进制：可继续使用，但本次会话无法检测冲突。
          const rows = await inv("load_holdings");
          return { rows: rows.map(normHolding), revision: null };
        }
      }, { save: false, recompute: false });
      state.holdingsError = null;
      state.holdingsLoaded = true;
      state.holdingsLoadState = "ready";
      computeSignals();
    } catch (e) {
      state.holdingsError = String(e);
      state.holdingsLoaded = true;
      state.holdingsLoadState = "error";
    } finally {
      holdingsLoadPromise = null;
      // T3：持仓读取完成亦属于后台刷新；走只读槽位，不碰搜索框/编辑抽屉。
      if (currentPage === "holdings") refreshHoldingsReadOnly({ review: true });
      else if (currentPage === "overview") renderOverview();
      else if (currentPage === "research") refreshResearchReadOnly();
    }
  })();
  return holdingsLoadPromise;
}

function normHolding(x) {
  // 未填写 ≠ 0：与 HM.normalizeRow 同语义（空白归 NaN，由校验拦截）。
  // 旧实现用 `?? 0`，会把缺失成本伪造成 0 并一路显示成 0.000。
  return { ...HM.normalizeRow(x), source: x.source ?? null, as_of: x.as_of ?? null };
}

/* ---------- 持仓提交队列（A2/A5：防止导入与编辑/删除互相覆盖） ----------
   队列机制在 holdings-model.js 的 createCommitQueue（生产函数，Node 测试共用）：
   操作出队时才读最新 rows；save_holdings 成功后才 setRows + bumpHoldingsRev。
   保存失败：磁盘与内存不变，弹层输入保留。 */
const commitQueue = HM.createCommitQueue({
  invoke: (cmd, args) => inv(cmd, args),
  getRows: () => state.rows,
  canSave: () => state.holdingsLoadState === "ready",
  getRevision: () => state.holdingsRevision,
  setRevision: (revision) => {
    state.holdingsRevision = revision == null ? null : String(revision);
  },
  save: async (holdings, expectedRevision) => {
    // 旧协议（加载时回退过 load_holdings）没有 revision：保留兼容保存路径。
    if (expectedRevision == null) {
      await inv("save_holdings", { holdings });
      return null;
    }
    const saved = await inv("save_holdings_checked", {
      holdings,
      expected_revision: expectedRevision,
    });
    if (!saved || typeof saved.revision !== "string") {
      throw new Error("save_holdings_checked 返回格式异常（缺少 revision）");
    }
    return saved.revision;
  },
  setRows: (rows) => {
    state.rows = rows;
    bumpHoldingsRev();
  },
});

function bumpHoldingsRev() {
  state.holdingsRev += 1;
}

/**
 * 把一次持仓提交加入串行队列。
 * op(rowsNow) 返回 { rows, error?, field? }；save=false 时只更新内存（如重新读取）。
 * 返回 Promise，resolve 为落盘后的持仓数组；失败时 reject（错误消息可展示给用户）。
 */
function commitHoldings(op, { save = true, recompute = true } = {}) {
  // recompute 是本函数的开关，不是队列的回调：队列的 recompute 必须是函数。
  return commitQueue.commit(op, {
    save,
    onChanged: () => {
      if (recompute) computeSignals();
    },
  });
}

/* 跨窗口冲突：只提示并允许重新读取；不自动合并、不清空草稿、不静默覆盖。 */
function isHoldingsConflictError(error) {
  return String(error ?? "").startsWith("HOLDINGS_CONFLICT:");
}

function holdingsConflictNoticeHtml() {
  return `<div class="error">持仓已在另一个窗口更新，请重新读取后再提交
    <div class="setting-actions" style="margin-top:8px">
      <button type="button" class="btn btn-ghost btn-sm" data-holdings-conflict-reload>重新读取</button>
    </div>
  </div>`;
}

function wireHoldingsConflictReload(root) {
  const btn = root?.querySelector("[data-holdings-conflict-reload]");
  btn?.addEventListener("click", async () => {
    if (btn.disabled || btn.getAttribute("aria-disabled") === "true" || !root.isConnected) return;
    const originalHtml = btn.innerHTML;
    setBusyButton(btn, true);
    btn.textContent = "重新读取中…";
    try {
      await loadHoldings();
    } finally {
      if (btn.isConnected) {
        setBusyButton(btn, false);
        btn.innerHTML = originalHtml;
      }
    }
    if (!root.isConnected) return;
    if (state.holdingsLoadState === "ready") {
      root.innerHTML = `<div class="settings-status ok">已重新读取，请再次提交。</div>`;
    } else {
      root.innerHTML = `<div class="error">重新读取失败：${esc(state.holdingsError || "未知错误")}</div>`;
    }
    if (root.id === "import-notice") scrollImportNotice();
  });
}


function holdingsItems(sigByCode) {
  return state.rows.map((row, index) => ({
    row,
    index,
    tech: sigByCode[String(row.code).trim()]?.tech || null,
    quote: sigByCode[String(row.code).trim()]?.quote || null,
    techError: sigByCode[String(row.code).trim()]?.error || "",
  }));
}

function filteredHoldingsItems(items) {
  const query = state.holdingsSearch.trim().toLowerCase();
  if (!query) return items;
  return items.filter(({ row }) =>
    `${row.name || ""} ${row.code || ""}`.toLowerCase().includes(query)
  );
}

function sortedHoldingsItems(items) {
  const { key, dir } = state.holdingsSort;
  if (key === "default") return items;
  const factor = dir === "desc" ? -1 : 1;
  const toneRank = (t) => (t === "strong" ? 1 : t === "weak" ? -1 : 0);
  const value = (item) => {
    const { row, tech, quote } = item;
    const quotePrice = Number.isFinite(quote?.price) && quote.price > 0 ? quote.price : null;
    switch (key) {
      case "name": return row.name || row.code || "";
      case "code": return row.code || "";
      case "price": return quotePrice ?? -Infinity;
      case "cost": return Number.isFinite(row.cost) ? row.cost : -Infinity;
      case "pnl":
        return quotePrice != null && Number.isFinite(row.cost) && row.cost > 0
          ? quotePrice / row.cost - 1
          : -Infinity;
      case "ret20": return tech?.metrics?.ret20 ?? -Infinity;
      case "signal": return tech ? toneRank(tech.tone) : -Infinity;
      default: return 0;
    }
  };
  return [...items].sort((a, b) => {
    const av = value(a);
    const bv = value(b);
    if (typeof av === "string" || typeof bv === "string") {
      return factor * String(av).localeCompare(String(bv), "zh-CN");
    }
    if (av === bv) return 0;
    return factor * (av > bv ? 1 : -1);
  });
}

function holdingsRowHtml(item) {
  const { row, index, tech, quote, techError } = item;
  const cost = finiteNumber(row.cost);
  const quotePrice = Number.isFinite(quote?.price) && quote.price > 0 ? quote.price : null;
  const pnl = quotePrice != null && cost !== null && cost > 0 ? quotePrice / cost - 1 : null;
  const pnlText = pnl !== null ? fmtPct(pnl) : "—";
  const pnlTitle = cost !== null && cost <= 0 ? "成本不大于 0，收益率不适用（成本与份额仍如实展示）" : "";
  const meta = row.source
    ? (row.as_of ? `${row.source} · 截至 ${row.as_of}` : `${row.source} · 数据日期未知`)
    : "";
  const name = row.name || tech?.name || "未命名";
  const priceText = quotePrice != null ? quotePrice.toFixed(3) : "—";
  const costText = cost !== null ? cost.toFixed(3) : "—";
  // 技术语气 chip：偏强/偏弱/中性（事实描述，不含加减仓指令）。
  const toneHtml = tech
    ? `<span class="verdict ${RM.toneClass(tech.tone)}">${RM.toneLabel(tech.tone)}</span>`
    : techError
      ? `<span class="verdict hold" title="${esc(techError)}">证据不足</span>`
      : "—";
  const selected = state.detailCode === row.code && isWideEnough();
  return `<tr class="hold-row${selected ? " is-selected" : ""}" data-hold-index="${index}">
    <th scope="row">
      <button type="button" class="hold-id" data-hold-code="${esc(row.code || "")}"
        aria-label="查看 ${esc(name)}（${esc(row.code || "—")}）详情" title="${esc(name)}">
        <span class="hold-name">${esc(name)}</span>
        <span class="hold-code">${esc(row.code || "—")}</span>
        ${meta ? `<span class="hold-meta">${esc(meta)}</span>` : ""}
      </button>
    </th>
    <td class="hold-num">${esc(priceText)}</td>
    <td class="hold-num">${esc(costText)}</td>
    <td class="hold-num hold-pnl ${pnl === null ? "" : pnl >= 0 ? "pos" : "neg"}" title="${esc(pnlTitle)}">${esc(pnlText)}</td>
    <td class="hold-num ${tech ? pctClass(tech.metrics.ret20) : ""}">${tech ? fmtPct(tech.metrics.ret20) : "—"}</td>
    <td>${toneHtml}</td>
    <td class="hold-row-end" aria-hidden="true">${icon("chevron")}</td>
  </tr>`;
}

function holdingsClearSearch() {
  state.holdingsSearch = "";
  const input = $("#holdings-search");
  if (input) {
    input.value = "";
    input.focus?.({ preventScroll: true });
  }
  renderHoldingsRows();
  requestAnimationFrame(() => $("#holdings-search")?.focus({ preventScroll: true }));
}

/** 只写 #hold-rows 只读区；搜索框/工具栏在 data-render-form 中，不重建。 */
function renderHoldingsRows(sigByCode) {
  const box = $("#hold-rows");
  if (!box) return;
  const sigs = sigByCode || currentHoldingsSigByCode();
  const items = sortedHoldingsItems(filteredHoldingsItems(holdingsItems(sigs)));
  const html = items.length
    ? items.map(holdingsRowHtml).join("")
    : `<tr><td class="hold-empty hold-empty-search" colspan="7">
        <div class="t1">没有匹配的持仓</div>
        <div class="t2">换个名称或代码关键词，或清除搜索查看全部。</div>
        <button type="button" class="btn btn-ghost btn-sm" id="hold-empty-clear">清除搜索</button>
      </td></tr>`;
  if (!writeReadOnlyHtml(box, html)) return;
  const count = $("#hold-count");
  if (count) count.textContent = state.holdingsSearch.trim() ? `${items.length} / ${state.rows.length} 只` : `${items.length} 只`;
  const clear = $("#holdings-clear");
  if (clear) clear.hidden = !state.holdingsSearch;
  $("#hold-empty-clear")?.addEventListener("click", holdingsClearSearch);
  box.querySelectorAll("[data-hold-index]").forEach((row) => {
    row.addEventListener("click", () => openHoldingDetailByCode(row.querySelector("[data-hold-code]").dataset.holdCode));
  });
}

/* ---------- 组合审阅（1.2.14）：映射绑定 / 同指数暴露 / 研究优先 ---------- */
let pfReviewSeq = 0;

async function ensureQuoteSnapshot(rev, gen = state.refreshGen) {
  const key = rev + ":" + gen;
  if (state.quoteSnapshot && state.quoteSnapshotKey === key) return state.quoteSnapshot;
  if (state.quotePromises.has(key)) return state.quotePromises.get(key);
  const p = (async () => {
    const snap = await inv("get_quote_snapshot", { holdings: state.rows });
    if (state.holdingsRev === rev && state.refreshGen === gen) {
      state.quoteSnapshot = snap;
      state.quoteSnapshotRev = rev;
      state.quoteSnapshotKey = key;
    }
    return snap;
  })().finally(() => { state.quotePromises.delete(key); });
  state.quotePromises.set(key, p);
  return p;
}

async function loadPortfolioReview() {
  const seq = ++pfReviewSeq;
  const body = $("#pf-review-body");
  if (!body) return;
  const { holdingsRev, refreshGen, rows } = state;
  const isCurrent = () => seq === pfReviewSeq && body.isConnected &&
    holdingsRev === state.holdingsRev && refreshGen === state.refreshGen;
  try {
    const snapshot = await ensureQuoteSnapshot(holdingsRev, refreshGen);
    if (!isCurrent()) return;
    const review = await inv("get_portfolio_review", { holdings: rows, quotes: snapshot.quotes });
    if (!isCurrent()) return;
    renderPortfolioReview(review);
  } catch (e) {
    if (!isCurrent()) return;
    writeReadOnlyHtml(body, `<div class="rs-note err">组合审阅读取失败：${esc(String(e))}</div>`);
  }
}

function renderPortfolioReview(rv) {
  const body = $("#pf-review-body");
  const sub = $("#pf-review-sub");
  if (!body) return;
  const exposures = (rv.index_exposures || []);
  const pr = rv.research_priority;
  if (sub) {
    // 首屏一行摘要：最大同指数暴露 + 研究优先状态；细节展开后可见。
    const top = exposures[0];
    const exposureLine = top
      ? `${top.index_name} ${fmtWan(top.market_value)}${top.weight != null ? ` · ${(top.weight * 100).toFixed(1)}%` : ""}`
      : `无已核验同指数暴露`;
    sub.textContent = `${exposureLine} · 有报价覆盖 ${fmtWan(rv.quoted_market_value)}${rv.unquoted_count ? ` · ${rv.unquoted_count} 只无报价` : ""} · 研究优先${pr.status === "ready" ? "就绪" : "未达成"}`;
  }
  const unverifiedCount = finiteNumber(rv.unverified_count);
  const exposureHtml = exposures.length
    ? exposures.map((e) => {
        const weight = finiteNumber(e.weight);
        const mv = finiteNumber(e.market_value);
        const w = weight !== null ? ` · 占有报价市值 ${(weight * 100).toFixed(1)}%` : "";
        return `<div class="rs-kv"><span class="k">${esc(e.index_name)}（${esc(e.index_code)}）</span><span class="v">${mv !== null ? fmtWanH(mv) : "—"}${w}</span></div>
          <div class="rs-note">经由：${(Array.isArray(e.funds) ? e.funds : []).map((f) => esc(f)).join("、")}</div>`;
      }).join("")
    : `<div class="rs-note">暂无已核验的同指数暴露（${unverifiedCount !== null ? unverifiedCount : "—"} 只持仓待核验/未登记/品类不适用；映射核验后方可聚合）。</div>`;
  const prHtml = pr.status === "ready"
    ? `<div class="rs-note" style="color:var(--teal)">研究优先状态：就绪（标的已核验、估值证据有效、关键风险有覆盖、资金纪律已确认）。</div>`
    : `<div class="rs-note" style="color:var(--orange)">研究优先状态：未达成。复核项：</div>
       <ul class="reasons">${pr.open_items.map((x) => `<li>${esc(x)}</li>`).join("")}</ul>`;
  writeReadOnlyHtml(body, `
    ${exposureHtml}
    ${prHtml}
    <div class="rs-note">映射核验要求：以基金公开文件（合同/招募说明书「跟踪标的」）复核后登记；未核验前不套用指数估值，行情照常展示。覆盖分母 = 有有效报价的已记录持仓市值，不外推家庭配置。</div>`);
}

/** 持仓页技术观察提示：相同文案的重复渲染不再触发 live region 播报。 */
let lastHoldNotesText = "";

/** 持仓页信号派生统一入口：整页显式渲染与后台只读刷新共用，避免两套口径。 */
function holdingsSignalView() {
  const signalView = RM.effectiveSignals(state.signals, state.signalsRev, state.holdingsRev);
  const effectiveSignals = signalView.signals;
  const stats = RM.portfolioStats(state.rows, effectiveSignals);
  const sigByCode = {};
  effectiveSignals.forEach((v) => { if (v?.holding) sigByCode[v.holding.code.trim()] = v; });
  const failedSignals = effectiveSignals.filter((v) => !v.tech);
  const firstSignalError = failedSignals.find((v) => v.error)?.error || "";
  const signalFailure = state.signalsError
    ? `技术观察计算失败：${state.signalsError}`
    : failedSignals.length
      ? `技术观察失败：${failedSignals.length} 只持仓未能生成观察${firstSignalError ? `（${firstSignalError}）` : ""}`
      : "";
  const signalStatus = state.signalsLoading
    ? "正在计算技术观察…"
    : signalView.stale
      ? "持仓已变化，技术观察待更新；当前不展示旧指标。"
      : "";
  const marketDate = state.market?.trade_date || "";
  const staleSignals = effectiveSignals.filter((v) => v.tech && Array.isArray(v.dates) &&
    v.dates.length > 0 && marketDate && v.dates[v.dates.length - 1] < marketDate);
  const staleNote = staleSignals.length
    ? `${staleSignals.length} 只技术观察的行情日期早于 ${marketDate}，可能来自缓存或停牌数据`
    : "";
  // D11：相同提示文案的重复渲染不再触发 live region 播报（内容变化才 polite）。
  const holdNoteEntries = [
    signalFailure ? { text: signalFailure, cls: "rs-note err" } : null,
    signalStatus ? { text: signalStatus, cls: "rs-note" } : null,
    staleNote ? { text: staleNote, cls: "rs-note" } : null,
  ].filter(Boolean);
  const holdNotesText = holdNoteEntries.map((e) => e.text).join("\n");
  const holdNotesRepeated = holdNotesText === lastHoldNotesText;
  lastHoldNotesText = holdNotesText;
  const holdNotesHtml = holdNoteEntries
    .map((e) => `<div class="${e.cls}">${esc(e.text)}</div>`).join("");
  return { signalView, stats, sigByCode, failedSignals, firstSignalError, signalFailure, signalStatus, staleSignals, staleNote, holdNotesText, holdNotesRepeated, holdNotesHtml };
}

function currentHoldingsSigByCode() {
  const sigByCode = {};
  const effectiveSignals = RM.effectiveSignals(state.signals, state.signalsRev, state.holdingsRev).signals;
  effectiveSignals.forEach((v) => { if (v?.holding) sigByCode[v.holding.code.trim()] = v; });
  return sigByCode;
}

function holdingsSummaryHtml(stats) {
  const cov = stats.coverage;
  return ledgerMetrics("持仓汇总", [
    { name: "市值", valueHtml: stats.hasPrice ? fmtWanH(stats.mv) : null, value: "—", note: "按有报价的持仓统计" },
    { name: "成本", valueHtml: stats.costCount > 0 ? fmtWanH(stats.cost) : null, value: "—", note: "按持仓成本价" },
    {
      name: "浮动盈亏",
      valueHtml: stats.pnlCount > 0 ? (stats.pnl >= 0 ? "+" : "") + fmtWanH(stats.pnl) : null,
      value: "—",
      note: `${stats.pnlCount > 0 ? (stats.pnlPct !== null ? fmtPct(stats.pnlPct) : "—") + " · " : ""}${stats.pnlCount} 只可计算 · 缺成本 ${stats.missingCost} · 成本不可用 ${stats.costNotUsable || 0} · 缺价 ${stats.missingPrice}`,
      tone: stats.pnlCount > 0 ? (stats.pnl >= 0 ? "pos" : "neg") : "",
    },
    { name: "技术观察", value: `${cov.observed} / ${state.rows.length}`, note: `偏强 ${cov.strong} · 中性 ${cov.neutral} · 偏弱 ${cov.weak}` },
  ].map((entry) => ({ ...entry, tooltip: entry.note })));
}

function holdingsNotesSlotInner(holdNotesText, holdNotesHtml, holdNotesRepeated) {
  return holdNotesText
    ? `<div class="hold-notes is-inline" role="status" aria-live="${holdNotesRepeated ? "off" : "polite"}">${holdNotesHtml}</div>`
    : "";
}

/** 详情模态同步单独抽出：只读刷新只同步详情，不碰持仓编辑弹层。 */
function syncOpenDetailSheet() {
  if (state.sheetKind === "detail" && state.detailCode && overlayEl.classList.contains("open")) {
    const refreshCode = state.detailCode;
    const refreshSeq = sheetSeq;
    const idx = holdingIndexByCode(refreshCode);
    if (idx >= 0) requestAnimationFrame(() => {
      // 回调执行时重新核对：原详情、证券代码、弹层代次与当前工作面。
      if (state.sheetKind !== "detail" || state.detailCode !== refreshCode || sheetSeq !== refreshSeq ||
          !overlayEl.classList.contains("open")) return;
      if (holdingIndexByCode(refreshCode) < 0) return;
      openHoldingDetailSheet(holdingIndexByCode(refreshCode));
    });
  }
}

/** T3：持仓页后台刷新只写只读槽位；搜索框/排序按钮/编辑抽屉与详情焦点不被重建。 */
function refreshHoldingsReadOnly(opts = {}) {
  if (currentPage !== "holdings") return false;
  const pane = $("#tab-holdings");
  if (!pane) return false;
  if (state.holdingsLoadState !== "ready" || state.holdingsError) {
    // 加载/错误骨架没有可编辑控件；显式切换状态仍需反映到页面。
    renderHoldings();
    return true;
  }
  if (!pane.querySelector || !pane.querySelector("#holdings-summary-slot")) {
    // 初次加载完成、从加载骨架过渡到完整页面：此时尚无任何表单控件。
    renderHoldings();
    return true;
  }
  const hv = holdingsSignalView();
  const statusSlot = $("#holdings-status-slot");
  const statusHtml = pageStatusHtml(marketStatusModel());
  if (!statusHtml && statusSlot && document.activeElement && statusSlot.contains?.(document.activeElement)) {
    const fallbackFocus = $("#tab-holdings .context-bar [data-retry-market]") || $("#holdings-search");
    fallbackFocus?.focus?.({ preventScroll: true });
  }
  writeReadOnlyHtml(statusSlot, statusHtml);
  writeReadOnlyHtml($("#holdings-summary-slot"), holdingsSummaryHtml(hv.stats));
  renderHoldingsRows(hv.sigByCode);
  writeReadOnlyHtml($("#hold-notes-slot"), holdingsNotesSlotInner(hv.holdNotesText, hv.holdNotesHtml, hv.holdNotesRepeated));
  // 编辑弹层打开时只刷新其背后的只读页面，绝不触碰编辑弹层；详情面板有焦点时先保留焦点。
  if (state.sheetKind !== "edit") {
    const panel = $("#detail-panel");
    const active = document.activeElement;
    if (!panel || !active || !panel.contains(active)) renderDetailPanel();
    syncOpenDetailSheet();
  }
  if (opts.review) loadPortfolioReview();
  return true;
}

/** T3：信号完成/失败后只更新消费信号的只读展示区；陈旧或不被接受的请求不得调用。 */
function refreshSignalReadOnlyViews() {
  if (currentPage === "holdings") refreshHoldingsReadOnly();
  else if (currentPage === "overview") renderOverview();
}

function renderHoldings() {
  const pane = $("#tab-holdings");
  if (!pane) return;
  const activeSearch = document.activeElement?.id === "holdings-search" ? document.activeElement : null;
  const searchPosition = activeSearch ? [activeSearch.selectionStart, activeSearch.selectionEnd] : null;
  // B2：后台刷新会整页重建；记录焦点（表头排序/持仓详情）与滚动位置，渲染后恢复。
  const activeEl = document.activeElement;
  const activeSortKey = activeEl && pane.contains(activeEl) ? (activeEl.dataset?.sort || "") : "";
  const activeHoldCode = activeEl && pane.contains(activeEl) && activeEl.classList?.contains("hold-id")
    ? (activeEl.dataset.holdCode || "")
    : "";
  const activeDetailPanel = activeEl?.id === "detail-panel";
  const paneScrollTop = pane.scrollTop;
  const detailScrollTop = $("#detail-panel")?.scrollTop ?? 0;
  const reviewOpen = $("#pf-review")?.open;
  const tableScroll = pane.querySelector(".hold-table-scroll");
  const scrollTop = tableScroll?.scrollTop ?? 0;
  const scrollLeft = tableScroll?.scrollLeft ?? 0;
  if (state.holdingsLoadState === "loading" && !state.rows.length) {
    disposePanelChart();
    pane.innerHTML = `
      <div class="page-head"><div class="page-title-row"><h1>持仓</h1>${demoBadgeHtml()}</div></div>
      <div class="rs-card"><span class="spinner on"></span> 正在读取持仓…</div>
      <div class="rs-note">读取完成前不会允许添加、导入或保存，避免用未确认的空表覆盖磁盘。</div>`;
    return;
  }
  if (state.holdingsError) {
    disposePanelChart();
    pane.innerHTML = `
      <div class="page-head">
        <div class="page-title-row"><h1>持仓</h1>${demoBadgeHtml()}</div>
        <div class="sub" style="color:var(--red)">持仓文件读取失败</div>
      </div>
      <div class="rs-card error" style="white-space:pre-wrap">${esc(state.holdingsError)}</div>
      <div class="rs-note">软件不会自动覆盖损坏文件。请修复或恢复 holdings.json.bak 后重试。</div>
      <div class="page-actions" style="margin-top:14px">
        <button class="btn btn-primary btn-sm" id="btn-retry-holdings">重新读取</button>
        <button class="btn btn-ghost btn-sm" id="btn-open-holdings-dir">打开数据目录</button>
      </div>`;
    $("#btn-retry-holdings")?.addEventListener("click", loadHoldings);
    $("#btn-open-holdings-dir")?.addEventListener("click", () =>
      inv("open_folder", { kind: "data" }).catch(() => {}));
    return;
  }
  // A3：同一有效信号入口；版本不一致时不展示旧指标。
  const hv = holdingsSignalView();
  const { stats, sigByCode, holdNotesText, holdNotesHtml, holdNotesRepeated } = hv;

  const sortLabel = (key, text) => {
    const active = state.holdingsSort.key === key;
    const asc = state.holdingsSort.dir === "asc";
    const dirText = active
      ? (asc ? "，当前升序，再次点击切换为降序" : "，当前降序，再次点击恢复默认顺序")
      : "";
    return `<th scope="col"${active ? ` aria-sort="${asc ? "ascending" : "descending"}"` : ""}>
      <button type="button" class="hold-sort${active ? ` ${asc ? "ascending" : "descending"}` : ""}"
        data-sort="${key}" aria-label="按${text}排序${dirText}">${text}${icon("chevron")}</button>
      </th>`;
  };
  const sortSpans = [
    sortLabel("name", "名称 / 代码"),
    sortLabel("price", "现价"),
    sortLabel("cost", "成本"),
    sortLabel("pnl", "浮盈"),
    sortLabel("ret20", "20 日"),
    sortLabel("signal", "技术语气"),
  ];
  // D4：宽屏（≥1280px 内容视口）且已有选中详情时，详情用右侧非模态面板；
  // 窄窗口回落到模态 sheet。
  const detailPanelOpen = state.detailCode != null && isWideEnough();
  const cov = stats.coverage;

  pane.innerHTML = `
    ${pageHead("持仓", { badge: `${state.rows.length} 只`, actions: `
      <button type="button" class="btn btn-ghost" id="btn-import">${icon("upload")}导入</button>
      <button type="button" class="btn btn-ghost" id="btn-ai">${icon("sparkle")}AI 解读</button>
      <button type="button" class="btn btn-primary" id="btn-add">${icon("plus")}添加持仓</button>` })}

    <div class="hold-status" id="holdings-status-slot" data-render-readonly>${pageStatusHtml(marketStatusModel())}</div>

    <div class="hold-summary is-compact" id="holdings-summary-slot" data-render-readonly>
      ${holdingsSummaryHtml(stats)}
    </div>

    <div class="hold-layout${detailPanelOpen ? " with-panel" : ""}">
      <div class="hold-list">
        <div class="hold-card hold-card-table">
          ${state.rows.length ? `
            <div class="hold-toolbar" data-render-form>
              <div class="hold-search">
                <input id="holdings-search" type="search" placeholder="搜索名称或代码"
                  value="${esc(state.holdingsSearch)}" aria-label="搜索持仓名称或代码" spellcheck="false" autocomplete="off">
                <button type="button" class="hold-clear" id="holdings-clear" aria-label="清除搜索" title="清除搜索" hidden>${icon("x")}</button>
              </div>
              <div class="hold-toolbar-right">
                <span class="section-meta" id="hold-count"></span>
                ${state.holdingsSort.key !== "default" ? `<button type="button" class="btn btn-quiet btn-sm" id="hold-sort-reset">恢复默认顺序</button>` : ""}
              </div>
            </div>
            <div class="hold-table-scroll" tabindex="0" role="region" aria-label="持仓账簿，可滚动">
              <table class="hold-table" aria-label="持仓明细">
                <colgroup><col class="hold-name-col"><col span="4"><col class="hold-tone-col"><col class="hold-end-col"></colgroup>
                <thead><tr>${sortSpans.join("")}<th scope="col" aria-label="详情"></th></tr></thead>
                <tbody id="hold-rows" data-render-readonly></tbody>
              </table>
            </div>
          ` : `<div class="hold-empty">
            <div class="t1">还没有持仓</div>
            <div class="t2">添加 ETF 代码与成本，或导入券商持仓文件 / 截图。保存后会自动生成技术观察（事实描述，不含加减仓）。</div>
            <button class="btn btn-primary btn-sm" id="btn-empty-add">${icon("plus")}添加第一只持仓</button>
          </div>`}
        </div>
        <div class="rs-note" style="margin-top:12px">技术观察按 MA20/60、20 日动量、RSI(14)、60 日回撤规则生成（实验参数）；红涨绿跌；只描述事实，不含交易指令。持仓与设置只保存在本机。</div>
      </div>
      <aside id="detail-panel" class="detail-panel" role="region" aria-label="持仓详情"
        tabindex="-1" ${detailPanelOpen ? "" : "hidden"}></aside>
    </div>

    <div id="hold-notes-slot" data-render-readonly>${holdingsNotesSlotInner(holdNotesText, holdNotesHtml, holdNotesRepeated)}</div>

    ${state.rows.length ? `
    <details class="pf-brief" id="pf-review"${reviewOpen ? " open" : ""}>
      <summary><span class="pf-brief-title">组合审阅</span><span class="pf-brief-line" id="pf-review-sub">读取中…</span>${icon("chevron")}</summary>
      <div id="pf-review-body" data-render-readonly><div class="rs-note">正在计算同指数暴露与研究优先状态…</div></div>
    </details>` : ""}`;

  $("#btn-add")?.addEventListener("click", () => openHoldingForm(null));
  $("#btn-empty-add")?.addEventListener("click", () => openHoldingForm(null));
  $("#btn-import")?.addEventListener("click", openImportSheet);
  $("#btn-ai")?.addEventListener("click", openAiReview);
  if (state.rows.length) {
    renderHoldingsRows(sigByCode);
    const ledger = pane.querySelector(".hold-table-scroll");
    if (ledger) { ledger.scrollTop = scrollTop; ledger.scrollLeft = scrollLeft; }
    renderDetailPanel();
    loadPortfolioReview();
    const search = $("#holdings-search");
    search?.addEventListener("input", (e) => {
      state.holdingsSearch = e.target.value ?? "";
      renderHoldingsRows();
    });
    $("#holdings-clear")?.addEventListener("click", () => {
      state.holdingsSearch = "";
      search.value = "";
      renderHoldingsRows();
      search.focus();
    });
    // P2：可见的排序复位入口；复位后按钮消失，焦点回到首个表头按钮。
    $("#hold-sort-reset")?.addEventListener("click", () => {
      state.holdingsSort = { key: "default", dir: "asc" };
      renderHoldings();
      requestAnimationFrame(() => document.querySelector("[data-sort]")?.focus({ preventScroll: true }));
    });
    if (search && searchPosition) {
      search.focus({ preventScroll: true });
      search.setSelectionRange(...searchPosition);
    }
    // B2：恢复页面/详情滚动与表头、详情按钮焦点（搜索框优先，避免抢焦点）。
    pane.scrollTop = paneScrollTop;
    const detailPanelEl = $("#detail-panel");
    if (detailPanelEl) detailPanelEl.scrollTop = detailScrollTop;
    if (!searchPosition && (activeSortKey || activeHoldCode || activeDetailPanel)) {
      requestAnimationFrame(() => {
        if (activeDetailPanel) {
          $("#detail-panel")?.focus({ preventScroll: true });
        } else if (activeSortKey) {
          document.querySelector(`[data-sort="${activeSortKey}"]`)?.focus({ preventScroll: true });
        } else if (activeHoldCode) {
          document.querySelector(`[data-hold-code="${CSS.escape(activeHoldCode)}"]`)?.focus({ preventScroll: true });
        }
      });
    }
    // A3/UX：列表已更新时，打开的详情模态必须同步当前数据，不能静默显示旧值。
    syncOpenDetailSheet();
    pane.querySelectorAll("[data-sort]").forEach((el) => {
      const applySort = () => {
        const key = el.dataset.sort;
        if (state.holdingsSort.key === key) {
          if (state.holdingsSort.dir === "asc") {
            state.holdingsSort.dir = "desc";
          } else {
            // 第三次点击当前列：恢复默认（录入）顺序，并移除 aria-sort。
            state.holdingsSort = { key: "default", dir: "asc" };
          }
        } else {
          state.holdingsSort = { key, dir: "asc" };
        }
        renderHoldings();
        requestAnimationFrame(() => {
          document.querySelector(`[data-sort="${key}"]`)?.focus();
        });
      };
      el.addEventListener("click", applySort);
    });
  }
}

/* ---------- 信号计算（A4：请求绑定持仓版本，旧结果不得覆盖新数据） ----------
   守卫语义由共享模块 view-guard.js 提供（Node 测试直接执行生产模块）。 */
const signalGate = VM.createRevisionGate();

async function computeSignals() {
  const req = signalGate.next(state.holdingsRev);
  state.signalsLoading = true;
  try {
    const snap = await ensureQuoteSnapshot(req.rev);
    if (!snap || !signalGate.accept(req, state.holdingsRev)) return;
    const result = await inv("compute_signals", { holdings: state.rows, quotes: snap.quotes });
    // 持仓版本已变或已有更新的请求：丢弃本结果，不覆盖新版本的成功结果。
    if (!signalGate.accept(req, state.holdingsRev)) return;
    state.signals = result;
    state.signalsRev = req.rev;
    state.signalsError = null;
  } catch (e) {
    // 旧请求失败：不清空新请求已经成功的结果。
    if (!signalGate.accept(req, state.holdingsRev)) return;
    state.signals = [];
    state.signalsRev = req.rev;
    state.signalsError = String(e);
    if (window.console) console.error(e);
  } finally {
    // CONTRACT-03：只有最新且版本仍一致的请求可以结束 loading 并刷新只读区；
    // 陈旧/不被接受的响应连当前页重绘都不触发（尤其不得整页重绘研报工作台）。
    if (signalGate.accept(req, state.holdingsRev)) {
      state.signalsLoading = false;
      refreshSignalReadOnlyViews();
    }
  }
}

function openHoldingForm(index) {
  const editing = index !== null && index !== undefined;
  const r = editing ? state.rows[index] : { code: "", name: "", cost: 0, shares: 0 };
  if (editing && !r) return;
  // 编辑表单从打开起锁定原始证券代码：后续行序变化、冲突重读都只按这个
  // 代码找目标，绝不沿用打开时的下标。
  const originalCode = editing ? String(r.code ?? "").trim() : null;
  // 编辑输入保留原始精度（A6）：只读展示才用 toFixed(3)。
  // B1：零成本与有限负成本必须忠实回显；只有缺失（NaN）才留空。
  const costInput = editing && Number.isFinite(Number(r.cost))
    ? String(Number(r.cost))
    : "";
  const deleteCode = originalCode;
  const deleteName = String(r.name ?? "").trim();
  openSheet(`${sheetHead(editing ? "编辑持仓" : "添加持仓")}
    <div id="hf-error" class="error" role="alert" hidden style="margin-bottom:10px"></div>
    <div class="form-row"><label for="hf-code">ETF 代码（6 位数字）</label><input id="hf-code" inputmode="numeric" placeholder="510300" aria-describedby="hf-error" value="${esc(r.code)}"></div>
    <div class="form-row"><label for="hf-name">名称</label><input id="hf-name" placeholder="沪深300ETF" aria-describedby="hf-error" value="${esc(r.name)}"></div>
    <div class="form-row"><label for="hf-cost">成本价</label><input id="hf-cost" inputmode="decimal" placeholder="3.900" aria-describedby="hf-error" value="${esc(costInput)}"></div>
    <div class="form-row"><label for="hf-shares">份额</label><input id="hf-shares" inputmode="decimal" placeholder="1000" aria-describedby="hf-error" value="${editing && Number.isFinite(Number(r.shares)) ? esc(String(Number(r.shares))) : ""}"></div>
    <div class="settings-status">代码需为 6 位数字；保存后自动刷新信号。</div>
    <div class="sheet-actions">
      ${editing ? `<button class="btn btn-ghost" id="hf-delete">${icon("trash")}删除</button>` : ""}
      <span class="spacer"></span>
      <button class="btn btn-ghost" id="hf-cancel">取消</button>
      <button class="btn btn-primary" id="hf-save">${icon("check")}保存</button>
    </div>`, { kind: "edit" });

  const readDraft = () => ({
    code: $("#hf-code")?.value ?? "",
    name: $("#hf-name")?.value ?? "",
    cost: $("#hf-cost")?.value ?? "",
    shares: $("#hf-shares")?.value ?? "",
  });
  const initialDraft = readDraft();

  const saveBtn = $("#hf-save");
  const deleteBtn = $("#hf-delete");
  const cancelBtn = $("#hf-cancel");
  const errorBox = $("#hf-error");
  const saveHtml = saveBtn ? saveBtn.innerHTML : "";
  let busy = false;

  const showError = (msg, field) => {
    if (errorBox && errorBox.isConnected) {
      errorBox.textContent = msg || "";
      errorBox.hidden = !msg;
    }
    // D6：错误与出错字段用 aria-invalid / aria-describedby 关联。
    document.querySelectorAll("#hf-code, #hf-name, #hf-cost, #hf-shares").forEach((el) => {
      el.removeAttribute("aria-invalid");
    });
    const target = field ? $(`#hf-${field}`) : null;
    if (target && msg) target.setAttribute("aria-invalid", "true");
  };
  const showConflict = () => {
    // 冲突不是字段校验错误：保留表单/输入，只给重新读取入口。
    showError("");
    if (errorBox && errorBox.isConnected) {
      errorBox.innerHTML = holdingsConflictNoticeHtml();
      errorBox.hidden = false;
      wireHoldingsConflictReload(errorBox);
    }
  };
  const focusField = (field) => {
    const id = { code: "#hf-code", cost: "#hf-cost", shares: "#hf-shares" }[field];
    if (id) $(id)?.focus();
  };
  const setBusy = (on, label) => {
    if (saveBtn && saveBtn.isConnected) {
      saveBtn.setAttribute("aria-disabled", on ? "true" : "false");
      if (on) saveBtn.setAttribute("aria-busy", "true");
      else saveBtn.removeAttribute("aria-busy");
      if (on && label) saveBtn.textContent = label;
      else if (!on) saveBtn.innerHTML = saveHtml;
    }
    if (deleteBtn && deleteBtn.isConnected) {
      deleteBtn.setAttribute("aria-disabled", on ? "true" : "false");
    }
    if (cancelBtn && cancelBtn.isConnected) {
      cancelBtn.setAttribute("aria-disabled", on ? "true" : "false");
    }
  };

  // 用户主动关闭时先过这里：保存/删除中拒绝关闭；有改动才弹未保存确认。
  sheetCloseGuard = async () => {
    if (busy) {
      showError("正在保存，请稍候…");
      return false;
    }
    if (!HM.isDraftDirty(initialDraft, readDraft())) return true;
    try {
      return Boolean(await confirm("持仓尚未保存，放弃修改？"));
    } catch (e) {
      return false;
    }
  };

  cancelBtn?.addEventListener("click", () => requestCloseSheet());
  saveBtn?.addEventListener("click", async () => {
    if (busy) return;
    const row = {
      code: $("#hf-code")?.value ?? "",
      name: $("#hf-name")?.value ?? "",
      cost: $("#hf-cost")?.value ?? "",
      shares: $("#hf-shares")?.value ?? "",
    };
    // A2：编辑身份是打开表单时的原始代码；不能用 state.rows[index] 重新推导，
    // 因为冲突重读/其他窗口增删后，旧下标可能已指向另一只证券。
    const targetIndex = editing
      ? state.rows.findIndex((x) => String(x.code ?? "").trim() === originalCode)
      : null;
    if (editing && targetIndex < 0) {
      showError("原持仓已不存在或代码已变更，请关闭表单后复核目标行（未写入任何数据）");
      return;
    }
    const res = HM.upsert(state.rows, row, editing ? targetIndex : null);
    if (res.error) {
      showError(res.error, res.field);
      focusField(res.field);
      return;
    }
    busy = true;
    showError("");
    setBusy(true, "保存中…");
    try {
      // 提交队列执行时才读取最新 state.rows：仍按原始代码查找目标；目标已
      // 不存在或代码已变更时拒绝，不用旧下标修改别的行。
      const rows = await commitHoldings((rowsNow) => {
        const idx = editing
          ? rowsNow.findIndex((x) => String(x.code ?? "").trim() === originalCode)
          : -1;
        if (editing && idx < 0) {
          return {
            rows: null,
            error: "原持仓已不存在或代码已变更，请关闭表单后复核目标行（未写入任何数据）",
          };
        }
        return HM.upsert(rowsNow, row, editing ? idx : null);
      });
      if (!rows.some((x) => String(x.code).trim() === String(row.code).trim())) {
        throw new Error("保存结果未包含本次修改，请重试");
      }
      if (saveBtn && saveBtn.isConnected) closeSheet();
      renderHoldings();
    } catch (e) {
      // 保存失败：state.rows 未变，弹层输入仍在，可修改后重试。
      if (isHoldingsConflictError(e)) showConflict();
      else showError("保存失败：" + e);
    } finally {
      busy = false;
      setBusy(false);
    }
  });
  deleteBtn?.addEventListener("click", async () => {
    if (busy) return;
    busy = true;
    setBusy(true);
    let confirmed;
    try {
      const deleteTarget = deleteName ? `「${deleteName}」（${deleteCode}）` : `「${deleteCode}」`;
      confirmed = await confirm(`确定删除持仓${deleteTarget}？仅从本地持仓列表移除，不删除历史行情缓存与研判报告。`);
    } catch (e) {
      busy = false;
      setBusy(false);
      return;
    }
    if (!confirmed) {
      busy = false;
      setBusy(false);
      return;
    }
    if (!saveBtn || !saveBtn.isConnected) {
      busy = false;
      setBusy(false);
      return;
    }
    showError("");
    try {
      // 按代码定位删除目标：出队时读取最新 rows，不能用旧下标盲删。
      await commitHoldings((rowsNow) => {
        const idx = rowsNow.findIndex((x) => String(x.code ?? "").trim() === deleteCode);
        if (idx < 0) return { rows: null, error: "该持仓已不存在，请刷新后重试" };
        return HM.remove(rowsNow, idx);
      });
      if (saveBtn && saveBtn.isConnected) closeSheet();
      renderHoldings();
    } catch (e) {
      if (isHoldingsConflictError(e)) showConflict();
      else showError("删除失败：" + e);
    } finally {
      busy = false;
      setBusy(false);
    }
  });
}

/* ---------- 持仓详情（D4）：宽屏用右侧非模态面板保留列表上下文，窄窗用模态 sheet。
   两者的正文共用 holdingDetailBody，行为（Esc/编辑/图表）各自绑定。
   第四组：详情上下文用证券代码（detailCode）而不是显示顺序下标——排序/搜索/
   增删后，同一持仓仍能定位；找不到（已删除）时如实收起。 ---------- */
function isWideEnough() {
  return window.innerWidth >= 1280;
}

function holdingIndexByCode(code) {
  const c = String(code || "").trim();
  if (!c) return -1;
  return state.rows.findIndex((r) => String(r.code).trim() === c);
}

function openHoldingDetailByCode(code) {
  const index = holdingIndexByCode(code);
  const r = index >= 0 ? state.rows[index] : null;
  if (!r) return;
  if (isWideEnough() && currentPage === "holdings" && !overlayEl.classList.contains("open")) {
    state.detailCode = String(r.code).trim();
    renderHoldings();
    requestAnimationFrame(() => $("#detail-panel")?.focus({ preventScroll: true }));
    return;
  }
  // 窄窗模态：先把焦点放到触发行，关闭/Esc 后才能归还到同一证券。
  document.querySelector(`[data-hold-code="${CSS.escape(String(r.code).trim())}"]`)?.focus?.();
  openHoldingDetailSheet(index);
}

function closeDetailPanel() {
  if (state.detailCode == null) return;
  const code = state.detailCode;
  state.detailCode = null;
  renderHoldings();
  requestAnimationFrame(() => {
    document.querySelector(`[data-hold-code="${CSS.escape(code)}"]`)?.focus?.();
  });
}

function disposePanelChart() {
  if (state.panelChart) { try { state.panelChart.dispose(); } catch (e) {} state.panelChart = null; }
}

function renderDetailPanel() {
  const panel = $("#detail-panel");
  if (!panel) return;
  if (state.detailCode == null || !isWideEnough()) {
    panel.hidden = true;
    panel.innerHTML = "";
    disposePanelChart();
    return;
  }
  const index = holdingIndexByCode(state.detailCode);
  const r = index >= 0 ? state.rows[index] : null;
  if (!r) {
    state.detailCode = null;
    panel.hidden = true;
    panel.innerHTML = "";
    disposePanelChart();
    return;
  }
  const { html, v } = holdingDetailBody(index);
  panel.hidden = false;
  panel.innerHTML = `
    <div class="dp-head is-sticky" data-detail-code="${esc(r.code)}">
      <span class="dp-title">${esc(r.name || r.code || "持仓详情")}</span>
      <button class="sheet-close" id="dp-close" aria-label="关闭详情">${icon("x")}</button>
    </div>
    ${html}
    <div class="sheet-actions">
      <button class="btn btn-ghost btn-sm" id="dp-edit">${icon("edit")}编辑</button>
      <span class="spacer"></span>
      <button class="btn btn-quiet btn-sm" id="dp-close-btn">关闭</button>
    </div>`;
  $("#dp-close")?.addEventListener("click", closeDetailPanel);
  $("#dp-close-btn")?.addEventListener("click", closeDetailPanel);
  $("#dp-edit")?.addEventListener("click", () => openHoldingForm(index));
  if (v?.tech) {
    const targetCode = String(r.code).trim();
    requestAnimationFrame(() => {
      if (currentPage !== "holdings" || !isWideEnough() || String(state.detailCode || "").trim() !== targetCode) return;
      initHoldingChart("holding-chart", v, "panel");
    });
  }
  const verifyBox = panel.querySelector?.("#etf-verify") || null;
  if (verifyBox) loadEtfVerify(String(r.code), verifyBox);
}

function holdingDetailBody(index) {
  const r = state.rows[index];
  if (!r) return { html: "", v: null };
  const v = RM.effectiveSignals(state.signals, state.signalsRev, state.holdingsRev)
    .signals.find((x) => x.holding.code.trim() === String(r.code).trim());
  const s = v?.tech;
  const q = v?.quote || null;
  const quotePrice = Number.isFinite(q?.price) && q.price > 0 ? q.price : null;
  const quoteMeta = q
    ? `${q.date ? `报价截至 ${q.date}` : "报价日期未知"} · ${q.source || "共享报价"}${q.error ? ` · ${q.error}` : ""}`
    : "共享报价缺失";
  const techError = v?.error || state.signalsError || "";
  const lastDate = Array.isArray(v?.dates) && v.dates.length ? v.dates[v.dates.length - 1] : "";
  const marketDate = state.market?.trade_date || "";
  const staleSignal = Boolean(lastDate && marketDate && lastDate < marketDate);
  // B8：详情与列表同口径——市值/浮盈不用 0 或技术尾价替代缺失；有效负成本计入金额，收益率仅 cost > 0 时计算。
  const sharesNum = finiteNumber(r.shares);
  const sharesOk = sharesNum !== null && sharesNum > 0;
  const costNum = finiteNumber(r.cost);
  const costValid = costNum !== null && costNum !== 0;
  const marketValue = quotePrice != null && sharesOk ? quotePrice * sharesNum : null;
  const pnlPct = quotePrice != null && costNum !== null && costNum > 0 ? quotePrice / costNum - 1 : null;
  const pnlAmount = quotePrice != null && costValid && sharesOk ? (quotePrice - costNum) * sharesNum : null;
  const marketValueText = quotePrice == null ? "—" : !sharesOk ? "不适用" : fmtWanH(marketValue);
  let pnlText = "—";
  let pnlTone = "";
  if (quotePrice != null && costValid) {
    const pctPart = pnlPct !== null ? fmtPct(pnlPct) : "—";
    if (pnlAmount !== null) {
      pnlText = `${pctPart} · ${pnlAmount >= 0 ? "+" : ""}${fmtWanH(pnlAmount)}`;
      pnlTone = pctClass(pnlAmount);
    } else if (pnlPct !== null) {
      pnlText = `${pctPart} · 金额—`;
      pnlTone = pctClass(pnlPct);
    }
  }
  const holdingMetrics = [
    ["份额", fmtShares(r.shares), ""],
    ["成本", costNum !== null ? costNum.toFixed(3) : "—", ""],
  ];
  const metrics = [
    ...holdingMetrics,
    ["现价", quotePrice != null ? quotePrice.toFixed(3) : "—", ""],
    ["持仓市值", marketValueText, ""],
    ["浮动盈亏", pnlText, pnlTone],
    ...(s ? [
      ["20 日动量", fmtPct(s.metrics.ret20), pctClass(s.metrics.ret20)],
      ["RSI (14)", s.metrics.rsi14.toFixed(0), ""],
      ["年化波动", `${(s.metrics.ann_vol * 100).toFixed(0)}%`, ""],
      ["距 60 日高点", `${(s.metrics.dd60 * 100).toFixed(1)}%`, ""],
    ] : []),
  ];

  const html = `
    <div class="detail-code">${esc(r.code)}${s ? ` · 技术语气 ${RM.toneLabel(s.tone)}` : ""}</div>
    ${r.source || r.as_of ? `<div class="detail-code">来源 ${esc(r.source || "—")}${r.as_of ? ` · 数据截至 ${esc(r.as_of)}` : " · 数据日期未知"}</div>` : ""}
    <div class="metrics">${metrics.map(([k, val, cls]) => `<div class="metric"><div class="k">${k}</div><div class="v ${cls}">${val}</div></div>`).join("")}</div>
    <div class="detail-code" style="margin-top:8px">${esc(quoteMeta)}</div>
    ${s ? `
      <div class="detail-code" style="margin-top:10px">技术观察行情截至 ${esc(lastDate || "—")}</div>
      ${staleSignal ? `<div class="error" style="margin-top:6px">技术观察行情早于市场数据日期 ${esc(marketDate)}，可能来自缓存或停牌数据。</div>` : ""}
      <ul class="reasons">${s.observations.map((o) => `<li>${esc(o.label)}<span class="hold-meta">（${esc(o.basis)}）</span></li>`).join("")}</ul>
      <div class="detail-code" style="margin-top:6px">价格口径：未复权收盘价、不含分红；除权日会在序列里留下跳空，均线与回撤可能因此失真。</div>
      <div class="chart" id="holding-chart" style="height:240px"></div>
    ` : `<div class="error">${esc(techError || "行情暂不可用，无法生成技术观察。")}</div>`}
    <section class="detail-evidence" id="etf-verify" aria-label="ETF 核验">
      <div class="rs-card-head"><span class="rs-card-title">ETF 核验</span><span class="rs-card-sub" id="etf-verify-sub">读取中…</span></div>
      <div id="etf-verify-body"><div class="rs-note">正在读取映射绑定、费率、折溢价与跟踪指标…</div></div>
    </section>`;
  return { html, v };
}

/** ETF 核验块异步填充（1.2.15）：映射/费率 + 同日折溢价 + 60 日跟踪偏离与误差。 */
async function loadEtfVerify(code, container) {
  const sub = container.querySelector("#etf-verify-sub");
  const body = container.querySelector("#etf-verify-body");
  if (!body) return;
  try {
    const m = await inv("get_etf_metrics", { fundCode: code });
    if (!body.isConnected) return;
    const b = m.binding;
    if (sub) {
      sub.textContent = `${b.status === "verified" ? "已核验" : b.status === "not_applicable" ? "品类不适用" : b.status === "pending" ? "待核验" : "未登记"} · 规则 ${m.metrics.rule_version}`;
    }
    const rows = [];
    const srcRow = (label, s) => {
      if (!s) return "";
      const date = s.as_of ? `数据日期 ${esc(s.as_of)}` : "数据日期未知";
      // 与「数据来源与日期」同口径：KLINE_INCOMPLETE 不标「回退缓存」，说明主源不完整/备源不足。
      const note = RM.sourceNote(s);
      return `<div class="rs-kv"><span class="k">${esc(label)}</span><span class="v">${esc(RM.statusLabel(s.status))} · ${date}${note ? ` · ${esc(note)}` : ""} · ${esc(s.reason)}</span></div>`;
    };
    rows.push(srcRow("净值", m.metrics.nav_source));
    rows.push(srcRow("ETF 收盘价", m.metrics.quote_source));
    rows.push(srcRow("跟踪指数行情", m.metrics.index_source));
    if (b.status === "verified") {
      rows.push(`<div class="rs-kv"><span class="k">绑定指数</span><span class="v">${esc(b.index_name)}（${esc(b.index_code)}）</span></div>`);
      // esc() 不过滤协议：只渲染 http/https 外链，其余降级为纯文本。
      const verifyHref = VM.safeHref(b.source_url);
      const verifyLink = verifyHref
        ? `<a href="${esc(verifyHref)}" target="_blank" rel="noreferrer">基金档案·基本概况</a>`
        : `<span>基金档案·基本概况</span>`;
      rows.push(`<div class="rs-kv"><span class="k">核验来源</span><span class="v">${verifyLink} · 复核于 ${esc(b.verified_at)}</span></div>`);
      rows.push(`<div class="rs-kv"><span class="k">管理费 / 托管费（每年）</span><span class="v">${esc(b.management_fee)} / ${esc(b.custody_fee)}</span></div>`);
      rows.push(`<div class="rs-kv"><span class="k">成立来分红</span><span class="v">${esc(b.dividend_note)}</span></div>`);
      const p = m.metrics.premium;
      const pOk = Number.isFinite(p.value) && Number.isFinite(p.close) && Number.isFinite(p.nav);
      if ((p.status === "available" || p.status === "stale") && pOk) {
        // B3：净值滞后（stale）时数值仍是历史事实，但必须标「历史参考」，
        // 不得当作当日折溢价呈现。
        const lagTag = p.status === "stale"
          ? (p.reason === "DATA_STALE" ? " · 历史参考（同日已过期）" : " · 历史参考（净值滞后）")
          : "";
        rows.push(`<div class="rs-kv"><span class="k">折溢价（同日）</span><span class="v"><span class="${p.value >= 0 ? "pos" : "neg"}">${(p.value * 100).toFixed(2)}%</span>${lagTag} · 截至 ${esc(p.as_of)}</span></div>`);
        rows.push(`<div class="rs-note">${esc(p.detail)}（收盘 ${p.close.toFixed(3)} / 净值 ${p.nav.toFixed(4)}）</div>`);
      } else {
        rows.push(`<div class="rs-kv"><span class="k">折溢价（同日）</span><span class="v">—（${esc(RM.statusLabel(p.status))} · ${esc(p.reason)}）</span></div>`);
        rows.push(`<div class="rs-note">${esc(p.detail)}</div>`);
      }
      const t = m.metrics.tracking;
      const diffNum = finiteNumber(t.difference);
      const errNum = finiteNumber(t.error_annualized);
      const diffOk = diffNum !== null;
      const errOk = errNum !== null;
      const windowNum = finiteNumber(t.window);
      const windowLabel = windowNum !== null ? windowNum : "—";
      if (t.status === "available" && diffOk && errOk) {
        rows.push(`<div class="rs-kv"><span class="k">跟踪偏离（近 ${windowLabel} 个共同日，百分点）</span><span class="v"><span class="${diffNum >= 0 ? "pos" : "neg"}">${(diffNum * 100).toFixed(2)}</span> · ${esc(t.start)}…${esc(t.end)}</span></div>`);
        rows.push(`<div class="rs-kv"><span class="k">跟踪误差（年化）</span><span class="v">${(errNum * 100).toFixed(2)}%</span></div>`);
      } else if (diffOk) {
        // B3：样本不足/断档时误差不计算；偏离本身如实呈现但标注仅作参考。
        rows.push(`<div class="rs-kv"><span class="k">跟踪偏离（近 ${windowLabel} 个共同日，百分点）</span><span class="v"><span class="${diffNum >= 0 ? "pos" : "neg"}">${(diffNum * 100).toFixed(2)}</span> · 仅作参考</span></div>`);
        rows.push(`<div class="rs-kv"><span class="k">跟踪误差（年化）</span><span class="v">—（${esc(RM.statusLabel(t.status))} · ${esc(t.reason)}）</span></div>`);
      } else {
        rows.push(`<div class="rs-kv"><span class="k">跟踪偏离/误差</span><span class="v">—（${esc(RM.statusLabel(t.status))} · ${esc(t.reason)}）</span></div>`);
      }
      rows.push(`<div class="rs-note">${esc(t.detail)}</div>`);
      const navLatest = finiteNumber(m.metrics.nav_latest);
      rows.push(`<div class="rs-note">净值截至 ${esc(m.metrics.nav_as_of || "—")}（${navLatest !== null ? navLatest.toFixed(4) : "—"}）；口径：价格为价格指数（不含成份股分红），净值为未复权单位净值。折溢价与跟踪指标只在日期可对齐时计算。</div>`);
    } else {
      rows.push(`<div class="rs-note">${esc(b.verification_note || "未登记：不按名称或涨跌猜指数。")}</div>`);
      const p = m.metrics.premium;
      rows.push(`<div class="rs-kv"><span class="k">折溢价/跟踪指标</span><span class="v">—（${esc(RM.statusLabel(p.status))} · ${esc(p.reason)}）</span></div>`);
      rows.push(`<div class="rs-note">${esc(p.detail)}</div>`);
    }
    body.innerHTML = rows.join("");
  } catch (e) {
    if (body.isConnected) {
      body.innerHTML = `<div class="rs-note err">ETF 核验读取失败：${esc(String(e))}</div>`;
    }
  }
}

function openHoldingDetailSheet(index) {
  const r = state.rows[index];
  if (!r) return;
  // 记录同一证券代码：窄窗模态 ↔ 宽窗侧栏切换时保持上下文。
  state.detailCode = String(r.code).trim();
  state.detailSheetOpen = true;
  const { html, v } = holdingDetailBody(index);
  const name = v?.tech?.name || r.name || r.code || "持仓详情";
  openSheet(`${sheetHead(name)}
    ${html}
    <div class="sheet-actions">
      <button class="btn btn-ghost" id="hd-edit">${icon("edit")}编辑</button>
      <span class="spacer"></span>
      <button class="btn btn-quiet" id="hd-close">关闭</button>
    </div>`, { wide: true, kind: "detail" });

  $("#hd-edit")?.addEventListener("click", () => openHoldingForm(index));
  $("#hd-close")?.addEventListener("click", () => requestCloseSheet());
  if (v?.tech) {
    const targetCode = String(r.code).trim();
    const token = sheetSeq;
    requestAnimationFrame(() => {
      if (token !== sheetSeq || !overlayEl.classList.contains("open") || state.sheetKind !== "detail") return;
      if (String(state.detailCode || "").trim() !== targetCode) return;
      initHoldingChart("holding-chart", v, "sheet");
    });
  }
  const verifyBox = sheetEl.querySelector?.("#etf-verify") || null;
  if (verifyBox) loadEtfVerify(String(r.code), verifyBox);
}

/** 格式化图表日期标签：安全处理缺失/短日期字符串。 */
function formatChartDateLabel(raw) {
  if (raw == null) return "—";
  const s = String(raw).trim();
  if (!s) return "—";
  return /^\d{4}-\d{2}-\d{2}/.test(s) ? s.slice(5, 10) : (s.length > 5 ? s.slice(5) : s);
}

/** 规范化图表序列，安全处理缺失日期与 NaN/null 收盘价。 */
function normalizeChartSeries(rawDates, rawCloses, limit = 0) {
  const closesArr = Array.isArray(rawCloses) ? rawCloses : [];
  const datesArr = Array.isArray(rawDates) ? rawDates : [];
  const start = limit > 0 ? Math.max(0, closesArr.length - limit) : 0;
  const dates = [];
  const closes = [];
  let validCount = 0;
  for (let i = start; i < closesArr.length; i++) {
    dates.push(formatChartDateLabel(datesArr[i]));
    const val = finiteNumber(closesArr[i]);
    if (val !== null) validCount += 1;
    closes.push(val);
  }
  return { dates, closes, validCount };
}

/** 计算移动均线序列：窗口内任一点缺失时返回 "-"，避免 NaN 污染整条曲线。 */
function computeMovingAverage(closes, window, digits = 4) {
  return closes.map((_, i) => {
    if (i + 1 < window) return "-";
    let sum = 0;
    for (let k = i + 1 - window; k <= i; k++) {
      const val = closes[k];
      if (val === null || !Number.isFinite(val)) return "-";
      sum += val;
    }
    return +(sum / window).toFixed(digits);
  });
}

const CHART_FALLBACK_TOKENS = {
  label: "#f0e7d6",
  label2: "#c8bca9",
  label3: "#aa9d8a",
  label4: "rgba(240, 231, 214, .24)",
  hairline: "rgba(240, 231, 214, .17)",
  surface: "#191612",
  surface2: "#211d18",
  bg: "#13110e",
  blue: "#94b2bb",
  red: "#e48371",
  green: "#92ae8b",
  orange: "#ddb468",
  chartArea: "rgba(148, 178, 187, .16)",
  sans: '"Noto Sans SC", "Source Han Sans SC", "Segoe UI Variable Text", "PingFang SC", "Microsoft YaHei UI", "Segoe UI", sans-serif',
  serif: '"Source Han Serif SC", "Noto Serif SC", "Noto Serif CJK SC", "Songti SC", "STZhongsong", "Sitka Heading", "Georgia", serif',
  num: '"Segoe UI Variable Display", "Segoe UI Variable Text", "Noto Sans SC", "Microsoft YaHei UI", sans-serif',
};

/** 从根元素实时读取 CSS 语义令牌，供 ECharts 纸面化主题使用。 */
function chartThemeTokens() {
  const style = typeof getComputedStyle === "function" && document?.documentElement
    ? getComputedStyle(document.documentElement)
    : null;
  const read = (cssVar, fallback) => {
    const v = style?.getPropertyValue?.(cssVar)?.trim();
    return v || fallback;
  };
  return {
    label: read("--label", CHART_FALLBACK_TOKENS.label),
    label2: read("--label-2", CHART_FALLBACK_TOKENS.label2),
    label3: read("--label-3", CHART_FALLBACK_TOKENS.label3),
    label4: read("--label-4", CHART_FALLBACK_TOKENS.label4),
    hairline: read("--hairline", CHART_FALLBACK_TOKENS.hairline),
    surface: read("--surface", CHART_FALLBACK_TOKENS.surface),
    surface2: read("--surface-2", CHART_FALLBACK_TOKENS.surface2),
    bg: read("--bg", CHART_FALLBACK_TOKENS.bg),
    blue: read("--blue", CHART_FALLBACK_TOKENS.blue),
    red: read("--red", CHART_FALLBACK_TOKENS.red),
    green: read("--green", CHART_FALLBACK_TOKENS.green),
    orange: read("--orange", CHART_FALLBACK_TOKENS.orange),
    chartArea: read("--chart-area", CHART_FALLBACK_TOKENS.chartArea),
    sans: read("--sans", CHART_FALLBACK_TOKENS.sans),
    serif: read("--serif", CHART_FALLBACK_TOKENS.serif),
    num: read("--num", CHART_FALLBACK_TOKENS.num),
  };
}

/** 遵守 UX-CONTRACT §8 与 data-motion：减少动效时图表动画时长置 0，否则 260ms。 */
function chartAnimationDuration() {
  const root = document?.documentElement;
  const domMotion = root?.dataset?.motion ?? root?.getAttribute?.("data-motion");
  if (domMotion === "reduced") return 0;
  if (domMotion === "full") return 260;
  if (motionName === "reduced") return 0;
  try {
    if (window.matchMedia?.("(prefers-reduced-motion: reduce)")?.matches) return 0;
  } catch (e) {}
  return 260;
}

/**
 * 构建「宋刻纸面化」折线图 ECharts option。
 * 统一坐标轴细线、虚线网格、十字准星、区域微渐变与宋体账簿 Tooltip。
 */
function buildLineChartOption({
  dates = [],
  series = [],
  gridRight = 10,
  xLabelDivisor = 5,
  digits = 3,
  unitSuffix = "",
  tokens = null,
  duration = null,
} = {}) {
  const t = tokens || chartThemeTokens();
  const animDuration = duration != null ? duration : chartAnimationDuration();
  const safeDates = (Array.isArray(dates) ? dates : []).map((d) => (d == null || String(d).trim() === "" ? "—" : String(d)));
  const labelInterval = safeDates.length ? Math.max(1, Math.floor(safeDates.length / Math.max(1, xLabelDivisor))) : 0;
  const serifFamily = String(t.serif || "").replace(/"/g, "'");
  const sansFamily = String(t.sans || "").replace(/"/g, "'");

  const normalizedSeries = (Array.isArray(series) ? series : []).map((raw, idx) => {
    const item = raw && typeof raw === "object" ? raw : {};
    const role = item.role || (idx === 0 ? "primary" : "");
    const isPrimary = role === "primary";
    const strokeColor = item.lineStyle?.color || item.itemStyle?.color || (
      isPrimary ? t.blue : role === "ma20" ? t.orange : role === "ma60" ? t.label3 : t.blue
    );
    const strokeWidth = item.lineStyle?.width ?? (isPrimary ? 2 : 1.25);
    const lineType = item.lineStyle?.type ?? (role === "ma60" ? "dashed" : "solid");
    const safeData = (Array.isArray(item.data) ? item.data : []).map((val) => {
      if (val === "-") return "-";
      return finiteNumber(val);
    });
    const built = {
      name: item.name ?? "",
      type: item.type || "line",
      data: safeData,
      showSymbol: item.showSymbol ?? false,
      symbol: "circle",
      symbolSize: 5,
      lineStyle: { width: strokeWidth, color: strokeColor, type: lineType },
      itemStyle: { color: strokeColor },
    };
    if (item.areaStyle) {
      built.areaStyle = item.areaStyle;
    } else if (isPrimary || item.area) {
      built.areaStyle = {
        color: {
          type: "linear",
          x: 0,
          y: 0,
          x2: 0,
          y2: 1,
          colorStops: [
            { offset: 0, color: t.chartArea },
            { offset: 1, color: "transparent" },
          ],
        },
      };
    }
    return built;
  });

  return {
    animation: animDuration > 0,
    animationDuration: animDuration,
    animationEasing: "cubicOut",
    grid: { left: 4, right: gridRight, top: 32, bottom: 4, containLabel: true },
    legend: {
      top: 0,
      right: 0,
      icon: "roundRect",
      itemWidth: 10,
      itemHeight: 2,
      itemGap: 14,
      textStyle: { color: t.label2, fontSize: 11, fontFamily: t.sans },
    },
    tooltip: {
      trigger: "axis",
      confine: true,
      backgroundColor: t.surface,
      borderColor: t.label4,
      borderWidth: 1,
      borderRadius: 2,
      padding: [8, 10],
      textStyle: { color: t.label, fontSize: 12, fontFamily: t.sans },
      extraCssText: "border-radius:2px;box-shadow:0 8px 24px rgba(0,0,0,0.2);",
      axisPointer: {
        type: "cross",
        lineStyle: { color: t.label4, type: "dashed", width: 1 },
        crossStyle: { color: t.label4, type: "dashed", width: 1 },
        label: {
          backgroundColor: t.surface2,
          borderColor: t.hairline,
          borderWidth: 1,
          borderRadius: 2,
          color: t.label2,
          fontSize: 10.5,
          fontFamily: t.sans,
        },
      },
      formatter: (params) => {
        const list = Array.isArray(params) ? params : [params];
        const head = list[0]?.axisValue ?? "—";
        const rows = list
          .filter((p) => p && p.value !== "-" && finiteNumber(p.value) !== null)
          .map((p) => {
            const numVal = finiteNumber(p.value);
            const numText = numVal.toFixed(digits) + unitSuffix;
            const dot = p.marker || (p.color ? `<span style="display:inline-block;width:6px;height:6px;border-radius:1px;background:${esc(p.color)};"></span>` : "");
            return `<div style="display:flex;align-items:center;justify-content:space-between;gap:14px;font-family:${esc(sansFamily)};line-height:1.55;">` +
              `<span style="display:inline-flex;align-items:center;gap:5px;color:${esc(t.label2)};">${dot}${esc(p.seriesName)}</span>` +
              `<b style="font-family:${esc(t.num || sansFamily)};font-variant-numeric:tabular-nums lining-nums;font-weight:600;color:${esc(t.label)};">${esc(numText)}</b>` +
            `</div>`;
          })
          .join("");
        return `<div style="font-family:${esc(serifFamily)};font-weight:600;font-size:12.5px;letter-spacing:0.015em;color:${esc(t.label)};padding-bottom:4px;margin-bottom:4px;border-bottom:1px solid ${esc(t.hairline)};">${esc(head)}</div>` +
          (rows || `<div style="color:${esc(t.label3)};font-size:11.5px;">—</div>`);
      },
    },
    xAxis: {
      type: "category",
      data: safeDates,
      boundaryGap: false,
      axisLine: { show: true, lineStyle: { color: t.hairline, width: 1 } },
      axisTick: { show: false },
      axisLabel: {
        color: t.label3,
        fontSize: 10.5,
        fontFamily: t.sans,
        interval: labelInterval,
      },
    },
    yAxis: {
      scale: true,
      axisLine: { show: false },
      axisTick: { show: false },
      axisPointer: { label: { precision: digits } },
      splitLine: { lineStyle: { color: t.hairline, type: "dashed", width: 1 } },
      axisLabel: {
        color: t.label3,
        fontSize: 10.5,
        fontFamily: t.sans,
        formatter: (val) => {
          const n = finiteNumber(val);
          if (n === null) return "—";
          return Number.isInteger(n) ? String(n) : String(+n.toFixed(digits));
        },
      },
    },
    series: normalizedSeries,
  };
}

/** 共享折线图构建与挂载：销毁同槽旧实例，rAF 二次校验连接与激活态后调整尺寸。 */
function mountLineChart({ div, refKey, isStillActive, dates, series, duration, gridRight = 10, xLabelDivisor = 5, digits = 3, unitSuffix = "" }) {
  if (!div || !div.isConnected || !window.echarts) return null;
  if (typeof isStillActive === "function" && !isStillActive()) return null;
  if (state[refKey]) { try { state[refKey].dispose(); } catch (e) {} state[refKey] = null; }
  const chart = echarts.init(div, null, { renderer: "canvas" });
  chart.setOption(buildLineChartOption({ dates, series, duration, gridRight, xLabelDivisor, digits, unitSuffix }));
  state[refKey] = chart;
  requestAnimationFrame(() => {
    if (state[refKey] !== chart || !div.isConnected) return;
    if (typeof isStillActive === "function" && !isStillActive()) return;
    try { chart.resize(); } catch (e) {}
  });
  return chart;
}

/**
 * 持仓走势图（第四组：侧栏面板与模态 sheet 各自管理实例）。
 * owner="panel" → state.panelChart；owner="sheet" → state.sheetChart。
 * 模态弹层开合只销毁 sheetChart，不波及侧栏面板的图；同一 owner 重建时
 * 只替换自己的旧实例。
 */
function initHoldingChart(divId, v, owner = "sheet") {
  const isStillActive = () => {
    if (owner === "panel") {
      const panel = $("#detail-panel");
      if (currentPage !== "holdings" || !isWideEnough() || state.detailCode == null) return false;
      if (!panel || !panel.isConnected || panel.hidden) return false;
      if (v?.holding?.code && String(v.holding.code).trim() !== String(state.detailCode).trim()) return false;
      return true;
    }
    if (!overlayEl.classList.contains("open") || state.sheetKind !== "detail") return false;
    if (v?.holding?.code && state.detailCode != null && String(v.holding.code).trim() !== String(state.detailCode).trim()) return false;
    return true;
  };
  if (!isStillActive() || !window.echarts) return;
  const scopeRoot = owner === "panel" ? $("#detail-panel") : $("#sheet");
  const scopedDiv = scopeRoot?.querySelector?.(`#${CSS.escape(divId)}`);
  const div = (scopedDiv && scopedDiv.id === divId ? scopedDiv : null) || document.getElementById(divId);
  const { dates, closes, validCount } = normalizeChartSeries(v?.dates, v?.closes, 250);
  if (!div || validCount < 2) return;
  mountLineChart({
    div,
    refKey: owner === "panel" ? "panelChart" : "sheetChart",
    isStillActive,
    dates,
    gridRight: 10,
    xLabelDivisor: 5,
    digits: 3,
    series: [
      {
        // C3：数据是 ETF 收盘价序列，图例不得写成「净值」。
        name: "收盘价", role: "primary", data: closes,
      },
      { name: "MA20", role: "ma20", data: computeMovingAverage(closes, 20, 4) },
      { name: "MA60", role: "ma60", data: computeMovingAverage(closes, 60, 4) },
    ],
  });
}

function resizeCharts() {
  try { if (state.idxChart) state.idxChart.resize(); } catch (e) {}
  try { if (state.sheetChart) state.sheetChart.resize(); } catch (e) {}
  try { if (state.panelChart) state.panelChart.resize(); } catch (e) {}
}
let lastWideLayout = isWideEnough();
let resizePending = false;
window.addEventListener("resize", () => {
  if (resizePending) return;
  resizePending = true;
  requestAnimationFrame(() => {
    resizePending = false;
    resizeCharts();
    const wide = isWideEnough();
    if (wide === lastWideLayout) return;
    lastWideLayout = wide;
    if (currentPage !== "holdings" || state.detailCode == null) return;
    // 只有详情弹层可跟随断点迁移；导入/编辑/AI/更新等工作面不得被详情顶替。
    if (overlayEl.classList.contains("open") && state.sheetKind !== "detail") {
      if (!wide) {
        // 窄窗收起背后侧栏并清掉 detailCode，避免关闭当前弹层后残留状态吃掉下一次 Esc。
        state.detailCode = null;
        renderDetailPanel();
      }
      return;
    }
    if (wide) {
      // 窄窗模态 → 宽窗侧栏：关闭模态但保留 detailCode，重渲染出侧栏。
      if (overlayEl.classList.contains("open")) closeSheet({ keepDetail: true });
      state.detailSheetOpen = false;
      renderHoldings();
    } else {
      // 宽窗侧栏 → 窄窗模态：保留代码，改为模态。
      const index = holdingIndexByCode(state.detailCode);
      const code = state.detailCode;
      state.detailSheetOpen = false;
      renderHoldings();
      document.querySelector(`[data-hold-code="${CSS.escape(code)}"]`)?.focus?.();
      if (index >= 0) openHoldingDetailSheet(index);
    }
  });
});

/* ---------- 导入（sheet） ---------- */
function openImportSheet() {
  // A2：提交期间阻止重开导入工作面（避免与挂起的合并产生数据歧义）。
  if (importCommitPending) {
    if (window.console) console.warn("导入提交进行中，暂不能重新打开导入工作面");
    return;
  }
  // D4：导入是专门的大工作面（宽屏并排「预览 + 原图/识别文本」），不受普通 680px 弹层限制。
  openSheet(`${sheetHead("导入持仓")}
    <div class="import-sheet" id="import-root"></div>`, { wide: true, max: true, kind: "import" });
  // A2：提交期间禁止关闭工作面（关闭会销毁 DOM，但队列仍会写盘——为避免
  // 「界面已关但还在写」的歧义，直接拦截关闭并提示）。
  sheetCloseGuard = async () => {
    if (importCommitPending) {
      const notice = $("#import-notice");
      if (notice) {
        notice.innerHTML = `<div class="error">正在提交导入内容，请等待完成后再关闭。</div>`;
      }
      return false;
    }
    return true;
  };
  renderImportShell("#import-root");
}

function renderImportShell(root = "#import-root") {
  const box = $(root);
  if (!box) return;
  box.innerHTML = `
    <div class="page-head">
      <div class="sub">优先导入券商导出的持仓文件（制表符文本 / CSV）；没有文件时再用持仓截图 OCR。结果会先进入预览，确认后再入库。</div>
    </div>
    <ol class="import-steps" aria-label="导入步骤">
      <li class="import-step" data-import-step="1"><b>1</b><span>选择来源</span></li>
      <li class="import-step" data-import-step="2"><b>2</b><span>核对预览</span></li>
      <li class="import-step" data-import-step="3"><b>3</b><span>确认合并</span></li>
    </ol>
    <div class="toolbar">
      <button id="btn-pick-file" class="btn btn-primary btn-sm">${icon("database")}选择持仓文件</button>
      <button id="btn-pick" class="btn btn-ghost btn-sm">${icon("photo")}选择持仓截图</button>
      <span id="ocr-spin" class="spinner"></span>
      <span id="ocr-status" class="hint" role="status" aria-live="polite" aria-atomic="true">文件导入优先 · OCR 备用</span>
    </div>
    <div id="import-error" role="alert" aria-atomic="true"></div>
    <div class="import-work" id="import-work">
      <div id="import-preview"></div>
      <div class="import-side">
        <div id="import-image"></div>
        <div id="import-raw"></div>
      </div>
    </div>
    <div id="import-notice" class="import-notice" role="status" aria-live="polite" aria-atomic="true"></div>
    <div id="import-confirm" class="import-confirm"></div>`;
  $("#btn-pick-file").addEventListener("click", pickAndParseHoldingsFile);
  $("#btn-pick").addEventListener("click", pickAndRecognize);
  // 关闭再打开时保留上一轮未提交的整批结果：预览/计数/来源/原图都从
  // state.ocr 还原。失败后若已有上一批，恢复上一批并显示错误；没有上一批
  // 则显示空态 + 错误。绝不让新路径与旧预览/勾选拼在一起。
  if (!state.ocr.busy) {
    if (hasOcrBatch()) {
      renderImportResult();
      if (state.ocr.error) {
        showImportError(`上次导入失败，已保留上一批结果：${state.ocr.error}`);
        setOcrStatus("上次导入失败，已保留上一批结果");
      } else {
        setOcrStatus(state.ocr.kind === "file" ? "解析完成（未合并）" : "识别完成（未合并）");
      }
    } else {
      $("#import-preview").innerHTML = emptyImportHtml();
      if (state.ocr.error) {
        showImportError(state.ocr.error);
        setOcrStatus("上次导入失败");
      }
    }
  }
  // 弹层被重新渲染时，若上一次识别仍在进行，恢复“进行中”外观，避免按钮看似可用却无响应。
  if (state.ocr.busy) {
    setPickDisabled(true);
    setOcrSpin(true);
    setOcrStatus(state.ocr.pendingKind === "file" ? "正在解析持仓文件…" : "识别中（PP-OCRv4）…");
  }
  if (!IS_TAURI) applyWebImportMode();
  syncImportSteps();
}

/** 导入三步条：无批次停在第 1 步，有预览进入第 2 步，提交中进入第 3 步；无批次时清空确认栏。 */
function syncImportSteps() {
  const current = importCommitPending ? 3 : hasOcrBatch() ? 2 : 1;
  document.querySelectorAll("[data-import-step]").forEach((el) => {
    const n = Number(el.dataset.importStep);
    el.dataset.state = n < current ? "done" : n === current ? "current" : "next";
    if (n === current) el.setAttribute("aria-current", "step");
    else el.removeAttribute("aria-current");
  });
  const bar = $("#import-confirm");
  if (bar && !hasOcrBatch()) bar.innerHTML = "";
}

/** 非桌面端：文件导入可用，截图 OCR 置灰并按运行态说明原因。 */
function applyWebImportMode() {
  const pick = $("#btn-pick");
  const ocrText = IS_SERVE
    ? "本地服务模式暂不支持截图 OCR，请在桌面版使用"
    : "截图 OCR 仅桌面版可用";
  if (pick) {
    pick.disabled = true;
    pick.title = ocrText;
    pick.setAttribute("aria-label", `选择持仓截图（${ocrText}）`);
    pick.setAttribute("aria-describedby", "ocr-web-note");
  }
  if (!$("#ocr-web-note")) {
    const note = document.createElement("span");
    note.id = "ocr-web-note";
    note.className = "hint";
    note.textContent = ocrText;
    $("#ocr-status")?.insertAdjacentElement("afterend", note);
  }
}

function emptyImportHtml() {
  return `<div class="empty-import">
    <svg class="ic ic-lg"><use href="#i-database"/></svg>
    <div class="t1">还没有导入持仓</div>
    <div class="t2">优先选择券商导出的持仓文件；文件里应包含「代码 / 名称 / 成本价 / 股票余额」等列。也可以用截图识别。</div>
  </div>`;
}

/* OCR 每次选择/识别分配递增 run id：弹层关闭/清空/新请求都会作废旧请求的回填。
   已提交批次另有 batchId：整批替换/清空时递增，图片等异步读取也按它丢弃旧结果。 */
let ocrRunSeq = 0;

function hasOcrBatch() {
  return state.ocr.kind === "file" || state.ocr.kind === "ocr";
}

function emptyOcrBatch() {
  return {
    kind: null,
    path: null,
    preview: [],
    lines: [],
    source: null,
    as_of: null,
    as_of_known: false,
    file_modified: null,
  };
}

/** 整批替换：所有字段一次写入，batchId 递增；旧请求/旧图片读取据此丢弃。 */
function setOcrBatch(batch) {
  const next = batch || emptyOcrBatch();
  state.ocr.batchId += 1;
  state.ocr.kind = next.kind ?? null;
  state.ocr.path = next.path ?? null;
  state.ocr.preview = Array.isArray(next.preview) ? next.preview : [];
  state.ocr.lines = Array.isArray(next.lines) ? next.lines : [];
  state.ocr.source = next.source ?? null;
  state.ocr.as_of = next.as_of ?? null;
  state.ocr.as_of_known = next.as_of_known === true;
  state.ocr.file_modified = next.file_modified ?? null;
  state.ocr.error = "";
}

function isCurrentOcrRun(runId) {
  return state.ocr.runId === runId;
}

function setOcrStatus(text) {
  const el = $("#ocr-status");
  if (el) el.textContent = text;
}

function setOcrSpin(on) {
  const el = $("#ocr-spin");
  if (el && el.classList) el.classList.toggle("on", !!on);
}

function setPickDisabled(disabled) {
  ["#btn-pick-file", "#btn-pick"].forEach((selector) => {
    const btn = $(selector);
    // 非桌面端没有 OCR：截图按钮始终保持禁用，即使导入流程结束时统一解禁。
    if (btn && btn.isConnected) btn.disabled = disabled || (selector === "#btn-pick" && RUNTIME !== "tauri");
  });
}

function clearImportError() {
  const box = $("#import-error");
  if (box) box.innerHTML = "";
}

/** 失败后恢复已提交批次（没有批次则显示空态）；错误提示由调用方展示。 */
function restoreOcrBatchView() {
  const prev = $("#import-preview");
  if (hasOcrBatch()) {
    renderImportResult();
    return;
  }
  if (prev) prev.innerHTML = emptyImportHtml();
  const img = $("#import-image");
  if (img) img.innerHTML = "";
  const raw = $("#import-raw");
  if (raw) raw.innerHTML = "";
}

function idleOcrStatus() {
  if (!hasOcrBatch()) return "文件导入优先 · OCR 备用";
  return state.ocr.kind === "file" ? "解析完成（未合并）" : "识别完成（未合并）";
}

/** 弹层关闭时作废进行中的识别，避免旧请求回填已销毁的 DOM；已提交批次保留。 */
function invalidateOcrRun() {
  ocrRunSeq += 1;
  state.ocr.runId = 0;
  state.ocr.pendingKind = null;
  state.ocr.busy = false;
}

async function pickAndRecognize() {
  if (state.ocr.busy || importCommitPending) return;
  // 文件对话框期间也占位，避免连续点击弹出多个选择框；先绑定代次，旧对话框返回不得启动 OCR。
  state.ocr.busy = true;
  state.ocr.pendingKind = "ocr";
  state.ocr.error = "";
  setPickDisabled(true);
  setOcrStatus("正在选择持仓截图…");
  clearImportError();
  const runId = ++ocrRunSeq;
  state.ocr.runId = runId;
  let path = null;
  try {
    // keep：界面仍在引用的当前批次预览，清理旧预览时不得被本次新图挤掉（P1-02）。
    path = await inv("pick_image", { keep: state.ocr.path });
  } catch (e) {
    if (!importCommitPending && isCurrentOcrRun(runId)) {
      state.ocr.error = "选择/准备预览图失败：" + e;
      showImportError(state.ocr.error);
      setOcrStatus("选择截图失败");
    }
  } finally {
    if (!path && !importCommitPending && isCurrentOcrRun(runId)) {
      state.ocr.busy = false;
      state.ocr.pendingKind = null;
      setPickDisabled(false);
      setOcrSpin(false);
      restoreOcrBatchView();
      if (!state.ocr.error) setOcrStatus(idleOcrStatus());
    }
  }
  if (!path) return;
  if (importCommitPending || !isCurrentOcrRun(runId)) return;
  await runOcr(path, runId);
}

async function pickAndParseHoldingsFile() {
  if (state.ocr.busy || importCommitPending) return;
  state.ocr.busy = true;
  state.ocr.pendingKind = "file";
  state.ocr.error = "";
  setPickDisabled(true);
  setOcrSpin(false);
  setOcrStatus("正在选择持仓文件…");
  clearImportError();
  const runId = ++ocrRunSeq;
  state.ocr.runId = runId;
  let path = null;
  try {
    path = await inv("pick_holdings_file");
    if (!path) {
      // 取消选择：不改动已提交批次。
      if (!importCommitPending && isCurrentOcrRun(runId)) setOcrStatus(idleOcrStatus());
      return;
    }
    // A2：保存期间或已开启新选择/关闭重开时，旧对话框返回不得换文件或重启合并。
    if (importCommitPending || !isCurrentOcrRun(runId)) return;
    // 选择后先不写 state.ocr.path：解析成功才整批替换，失败保留上一批。
    const res = await inv("parse_holdings_file", { path });
    if (importCommitPending || !isCurrentOcrRun(runId)) return;
    const asOfKnown = res.as_of_known === true;
    const preview = (Array.isArray(res.rows) ? res.rows : []).map(normHolding).map((r) => ({
      ...r,
      // B1：每行带上「数据日期已知与否」标记——未知时合并会连同新来源清除旧日期。
      as_of_known: asOfKnown,
    }));
    setOcrBatch({
      kind: "file",
      path,
      preview,
      lines: [],
      source: res.source ?? null,
      as_of: res.as_of || null,
      as_of_known: asOfKnown,
      file_modified: res.file_modified || null,
    });
    setOcrSpin(false);
    setOcrStatus(`解析完成：${preview.length} 行${res.skipped ? ` · 跳过 ${res.skipped} 行` : ""}`);
    clearImportError();
    renderImportResult();
  } catch (e) {
    // 当前请求失败：上一批（若存在）原样保留；没有上一批则空态 + 错误。
    if (importCommitPending || !isCurrentOcrRun(runId)) return;
    state.ocr.error = String(e);
    showImportError(e);
    setOcrSpin(false);
    setOcrStatus("文件解析失败");
    restoreOcrBatchView();
  } finally {
    if (!importCommitPending && isCurrentOcrRun(runId)) {
      state.ocr.busy = false;
      state.ocr.pendingKind = null;
      setPickDisabled(false);
      setOcrSpin(false);
    }
  }
}

async function runOcr(path, runId) {
  if (importCommitPending || !isCurrentOcrRun(runId)) return;
  state.ocr.pendingKind = "ocr";
  setOcrSpin(true);
  setOcrStatus("识别中（PP-OCRv4）…");
  clearImportError();
  try {
    const res = await inv("run_ocr", { path });
    // 旧请求（弹层已关闭、已清空、已发起新导入或正在保存）：丢弃结果。
    if (importCommitPending || !isCurrentOcrRun(runId)) return;
    // OCR 行的 cost/shares 可能是 null（未识别），不能经过 normHolding 变成 0。
    const preview = (Array.isArray(res.preview) ? res.preview : []).map((row) => ({
      code: String(row.code ?? "").trim(),
      name: String(row.name ?? "").trim(),
      cost: row.cost == null || !Number.isFinite(Number(row.cost)) ? null : Number(row.cost),
      shares: row.shares == null || !Number.isFinite(Number(row.shares)) ? null : Number(row.shares),
      requires_manual_review: row.requires_manual_review !== false,
      reviewed: false,
    }));
    const lines = Array.isArray(res.lines) ? res.lines : [];
    // 整批替换：图片路径、文本、行、来源/日期、勾选状态一次更新。
    setOcrBatch({
      kind: "ocr",
      path,
      preview,
      lines,
      source: null,
      as_of: null,
      // OCR 结果没有券商文件日期：不能继承上一次文件导入的「日期已知」标记。
      as_of_known: false,
      file_modified: null,
    });
    setOcrStatus(`识别完成：${lines.length} 行文本`);
    renderImportResult();
  } catch (e) {
    if (importCommitPending || !isCurrentOcrRun(runId)) return;
    state.ocr.error = String(e);
    showImportError(e);
    setOcrStatus("识别失败");
    // 失败只显示上一批；新截图路径从未写入 state.ocr。
    restoreOcrBatchView();
  } finally {
    if (!importCommitPending && isCurrentOcrRun(runId)) {
      state.ocr.busy = false;
      state.ocr.pendingKind = null;
      setPickDisabled(false);
      setOcrSpin(false);
    }
  }
}

function showImportError(msg) {
  const box = $("#import-error");
  if (!box) return;
  box.innerHTML = `<div class="error">${esc(msg)}</div>`;
}

/** 合并提示在粘性确认栏上方：滚到最近可见位置，scroll-margin-bottom 预留栏高。 */
function scrollImportNotice() {
  const notice = $("#import-notice");
  if (notice && notice.isConnected) notice.scrollIntoView({ block: "nearest" });
}

function showPreviewFailure(img, detail = "") {
  if (!img || !img.isConnected) return;
  const disabled = importCommitPending ? " disabled" : "";
  img.innerHTML = `<div class="rs-card"><div class="card-head"><span class="card-title">原图</span><span class="card-sub">预览载入失败</span></div><div class="error">无法载入识别截图；请确认文件仍在应用允许的预览目录内，或重新选择截图。${detail ? `（${esc(detail)}）` : ""}</div><div class="sheet-actions"><button class="btn btn-ghost btn-sm" id="btn-repick-image"${disabled}>重新选择截图</button></div></div>`;
  $("#btn-repick-image")?.addEventListener("click", () => { if (!importCommitPending) pickAndRecognize(); });
}

function renderImportResult({ keepPreview = false } = {}) {
  const prev = $("#import-preview");
  if (!prev) return;
  if (!hasOcrBatch()) {
    prev.innerHTML = emptyImportHtml();
    syncImportSteps();
    return;
  }
  const isFile = state.ocr.kind === "file";
  const initialDup = HM.findDuplicateCodes(state.ocr.preview);
  const dupHintText = (codes) => (codes.length
    ? `本批次存在重复证券代码（${codes.join("、")}），请先删除或修改重复行后再合并；不会静默覆盖前一行。`
    : "");
  // OCR 行的字段可能是「未识别」（null）：空输入框 + 待确认标记，
  // 与「识别为零」区分；必须补全后才能合并。
  const rowsHtml = state.ocr.preview.map((row, i) => {
    const costKnown = row.cost != null && Number.isFinite(Number(row.cost));
    const sharesKnown = row.shares != null && Number.isFinite(Number(row.shares));
    const pending = !costKnown || !sharesKnown;
    const isDup = initialDup.indices.has(i);
    return `
    <div class="row-grid${pending ? " row-pending" : ""}${isDup ? " row-duplicate" : ""}" data-row-index="${i}">
      <input class="cell num" data-i="${i}" data-k="code" value="${esc(row.code)}" aria-label="第 ${i + 1} 行代码"${isDup ? ' aria-invalid="true" aria-describedby="import-dup-hint"' : ""}>
      <input class="cell" data-i="${i}" data-k="name" value="${esc(row.name || "")}" aria-label="第 ${i + 1} 行名称">
      <input class="cell num" data-i="${i}" data-k="cost" value="${costKnown ? esc(String(Number(row.cost))) : ""}"
        placeholder="${costKnown ? "" : "待确认"}" aria-label="第 ${i + 1} 行成本价${costKnown ? "" : "（未识别，请填写）"}"
        ${costKnown ? "" : 'aria-describedby="ocr-pending-hint"'}>
      <input class="cell num" data-i="${i}" data-k="shares" value="${sharesKnown ? esc(String(Number(row.shares))) : ""}"
        placeholder="${sharesKnown ? "" : "待确认"}" aria-label="第 ${i + 1} 行份额${sharesKnown ? "" : "（未识别，请填写）"}"
        ${sharesKnown ? "" : 'aria-describedby="ocr-pending-hint"'}>
      ${!isFile ? `<label class="ocr-review" title="逐行核对后勾选">
        <input type="checkbox" data-review="${i}" ${row.reviewed ? "checked" : ""}> 已核对
      </label>` : `<span class="ocr-review" aria-hidden="true"></span>`}
      <button class="icon-btn sm" data-del="${i}" title="删除此行" aria-label="删除第 ${i + 1} 行${row.code ? `（${esc(row.code)}）` : ""}">${icon("trash")}</button>
    </div>`;
  }).join("");
  const sourceText = isFile && state.ocr.source ? `来源 ${state.ocr.source}` : "";
  // OCR 模式下预览与「原图/识别文本」并排；文件模式单列（无原图）。
  $(".import-work")?.classList.toggle("two-col", !isFile);
  // 数据日期未知时如实显示；文件修改时间单独命名，不冒充数据日期（A7）。
  const asOfText = isFile ? (state.ocr.as_of ? `数据截至 ${state.ocr.as_of}` : "数据截至 未知") : "";
  const modifiedText = isFile && state.ocr.file_modified ? `文件修改于 ${state.ocr.file_modified}` : "";
  // B3：计数抽成函数，勾选/改字段后就地更新，不重建预览 DOM。
  const buildCounts = () => {
    const dup = HM.findDuplicateCodes(state.ocr.preview);
    const simNow = dup.codes.length
      ? { added: 0, updated: 0, skipped: 0 }
      : HM.mergeOcr(state.rows, state.ocr.preview);
    const pending = state.ocr.preview.filter((r) =>
      r.cost == null || !Number.isFinite(Number(r.cost)) || r.shares == null || !Number.isFinite(Number(r.shares))).length;
    const unreviewed = state.ocr.preview.filter((r) => r.requires_manual_review && r.reviewed !== true).length;
    const dupSummary = dup.codes.length
      ? `重复代码 ${dup.codes.length} 项（${dup.codes.slice(0, 3).join("、")}${dup.codes.length > 3 ? " 等" : ""}）`
      : "";
    const text = [
      sourceText,
      asOfText,
      modifiedText,
      dupSummary || `新增 ${simNow.added}`,
      dupSummary ? "" : `更新 ${simNow.updated}`,
      !dupSummary && simNow.skipped ? `跳过 ${simNow.skipped} 行（未核对/无效）` : "",
      pending ? `待确认 ${pending} 行` : "",
      unreviewed ? `待核对 ${unreviewed} 行` : "",
    ].filter(Boolean).join(" · ");
    return { text, pending, dup };
  };
  const initialCounts = buildCounts();
  const metaText = initialCounts.text;
  const pendingCount = initialCounts.pending;
  prev.innerHTML = `
    <div class="rs-card">
      <div class="card-head">
        <span class="card-title">${isFile ? "文件导入结果" : "识别结果"}</span>
        <span class="card-sub">${esc(metaText || "可直接修改再入库")}</span>
      </div>
      <div class="row-grid head"><span>代码</span><span>名称</span><span>成本价</span><span>份额</span><span>${isFile ? "" : "核对"}</span><span></span></div>
      <div id="ocr-rows">${rowsHtml || `<div style="font-size:13px;color:var(--label-2);padding:8px 2px">未解析出有效持仓行。</div>`}</div>
      ${!isFile ? `<div class="hint" style="margin-top:8px">OCR 结果必须逐行人工核对：代码、成本与份额都可能识别错（基线合成图 510300 被识别成 510388）。未核对前不要合并；无法确认的行请留空或删除。</div>` : ""}
      <div id="import-dup-hint" class="error" role="alert" style="margin-top:8px"${initialDup.codes.length ? "" : " hidden"}>${esc(dupHintText(initialDup.codes))}</div>
      <div id="ocr-pending-hint" class="hint" style="margin-top:8px"${pendingCount ? "" : " hidden"}>${pendingCount ? `有 ${pendingCount} 行的成本价 / 份额未识别（输入框为空），请确认填写后再合并；不会用猜测值或 0 覆盖已有持仓。` : ""}</div>
    </div>`;

  // 确认栏：合并/清空只在这里渲染一次，避免与旧卡头按钮产生重复 ID。
  const confirm = $("#import-confirm");
  if (confirm) {
    confirm.innerHTML = `<div class="import-confirm-summary" id="import-confirm-summary">${esc(metaText || "可直接修改再入库")}</div>
      <div class="import-confirm-actions">
        <button id="btn-clear-ocr" class="btn btn-ghost btn-sm">清空</button>
        <button id="btn-merge" class="btn btn-primary btn-sm">${icon("check")}合并到持仓</button>
      </div>`;
    $("#btn-merge")?.addEventListener("click", mergePreview);
    $("#btn-clear-ocr")?.addEventListener("click", clearImportBatch);
  }

  // B3：就地更新计数/提示，不重建行 DOM（焦点留在当前复选框/输入框）。
  const updateCounts = () => {
    const counts = buildCounts();
    const sub = prev.querySelector(".card-sub");
    if (sub) sub.textContent = counts.text || "可直接修改再入库";
    const dupHint = prev.querySelector("#import-dup-hint");
    if (dupHint) {
      dupHint.hidden = counts.dup.codes.length === 0;
      dupHint.textContent = dupHintText(counts.dup.codes);
    }
    prev.querySelectorAll(".row-grid[data-row-index]").forEach((rowEl) => {
      const idx = +rowEl.dataset.rowIndex;
      const isDup = counts.dup.indices.has(idx);
      rowEl.classList.toggle("row-duplicate", isDup);
      const codeInput = rowEl.querySelector('input[data-k="code"]');
      if (codeInput) {
        if (isDup) {
          codeInput.setAttribute("aria-invalid", "true");
          codeInput.setAttribute("aria-describedby", "import-dup-hint");
        } else {
          codeInput.removeAttribute("aria-invalid");
          if (codeInput.getAttribute("aria-describedby") === "import-dup-hint") {
            codeInput.removeAttribute("aria-describedby");
          }
        }
      }
    });
    const hint = prev.querySelector("#ocr-pending-hint");
    if (hint) {
      hint.hidden = counts.pending === 0;
      hint.textContent = counts.pending
        ? `有 ${counts.pending} 行的成本价 / 份额未识别（输入框为空），请确认填写后再合并；不会用猜测值或 0 覆盖已有持仓。`
        : "";
    }
    const confirmSub = $("#import-confirm-summary");
    if (confirmSub) confirmSub.textContent = counts.text || "可直接修改再入库";
  };

  prev.querySelectorAll("input[data-i]").forEach((inp) => {
    inp.addEventListener("input", () => {
      const i = +inp.dataset.i;
      const k = inp.dataset.k;
      const row = state.ocr.preview[i];
      if (!row) return;
      if (k === "cost" || k === "shares") {
        const raw = String(inp.value ?? "").trim();
        const num = raw === "" ? null : Number(raw.replace(/,/g, ""));
        row[k] = num != null && Number.isFinite(num) ? num : null;
      } else {
        row[k] = inp.value ?? "";
      }
      // 改动任何已核对字段 → 重新变为待核对。
      if (row.requires_manual_review) {
        row.reviewed = false;
        const cb = prev.querySelector(`input[data-review="${i}"]`);
        if (cb) cb.checked = false;
      }
      // B3：行内待确认样式与计数同一帧更新，不重建表格。
      const rowEl = inp.closest(".row-grid");
      if (rowEl) {
        const pending = row.cost == null || !Number.isFinite(Number(row.cost)) ||
          row.shares == null || !Number.isFinite(Number(row.shares));
        rowEl.classList.toggle("row-pending", pending);
      }
      updateCounts();
    });
  });
  prev.querySelectorAll("input[data-review]").forEach((cb) => {
    cb.addEventListener("change", () => {
      const row = state.ocr.preview[+cb.dataset.review];
      if (!row) return;
      row.reviewed = cb.checked === true;
      // B3：勾选/取消只更新计数，不重建 DOM，焦点留在当前复选框。
      updateCounts();
    });
  });
  prev.querySelectorAll("button[data-del]").forEach((btn) => {
    btn.addEventListener("click", () => {
      state.ocr.preview.splice(+btn.dataset.del, 1);
      renderImportResult();
    });
  });

  const img = $("#import-image");
  const raw = $("#import-raw");
  if (!isFile) {
    const previewPath = state.ocr.path;
    const batchId = state.ocr.batchId;
    if (!(keepPreview && img.querySelector("img.preview-img"))) {
    img.innerHTML = `<div class="rs-card"><div class="card-head"><span class="card-title">原图</span><span class="card-sub">正在载入预览…</span></div></div>`;
    // A2：通过 IPC 读回 data URL，不依赖 asset 协议目录作用域；隔离 APPDATA 下也可核对原图。
    (async () => {
      try {
        const dataUrl = await inv("read_ocr_preview", { path: previewPath });
        // 批次已整批替换/清空，或弹层已关闭：旧图不得回填到新批次。
        if (!img.isConnected || state.ocr.batchId !== batchId) return;
        // 后端返回值不得直接拼进 src：只接受 base64 图片 data URL，并转义属性。
        const previewSrc = VM.safeImageSrc(dataUrl);
        if (!previewSrc) {
          showPreviewFailure(img, "预览数据不是受支持的图片");
          return;
        }
        img.innerHTML = `<div class="rs-card"><div class="card-head" style="margin-bottom:6px"><span class="card-title">原图</span><span class="card-sub">识别输入</span></div><img class="preview-img" style="margin-top:0" src="${esc(previewSrc)}" alt="持仓截图预览"></div>`;
        const previewImg = img.querySelector("img.preview-img");
        previewImg?.addEventListener("error", () => showPreviewFailure(img));
      } catch (e) {
        if (!img.isConnected || state.ocr.batchId !== batchId) return;
        showPreviewFailure(img, String(e));
      }
    })();
    }
    raw.innerHTML = `<details class="raw"><summary>识别文本（调试）</summary><pre>${state.ocr.lines.map((l) => `[${Math.round(l.bbox[0])},${Math.round(l.bbox[1])}] ${l.score.toFixed(2)} ${esc(l.text)}`).join("\n")}</pre></details>`;
  } else {
    img.innerHTML = "";
    raw.innerHTML = "";
  }
  syncImportSteps();
}

/** 清空即作废已启动的选择/解析/OCR；迟到的成功或失败不得回填。 */
function clearImportBatch() {
  state.ocr.runId = ++ocrRunSeq;
  state.ocr.busy = false;
  state.ocr.pendingKind = null;
  setPickDisabled(false);
  setOcrSpin(false);
  setOcrBatch(emptyOcrBatch());
  clearImportError();
  const pv = $("#import-preview");
  if (pv) pv.innerHTML = emptyImportHtml();
  const imgBox = $("#import-image");
  if (imgBox) imgBox.innerHTML = "";
  const notice = $("#import-notice");
  if (notice) notice.innerHTML = "";
  const raw = $("#import-raw");
  if (raw) raw.innerHTML = "";
  setOcrStatus("文件导入优先 · OCR 备用");
  syncImportSteps();
}

let importCommitPending = false;

/** A2：提交期间禁用导入工作面内可能导致数据歧义的控件。 */
function setImportControlsDisabled(disabled) {
  // 合并按钮只标记 aria-disabled：保持可聚焦，Enter 后不把焦点丢给 body；
  // 实际双击/重复提交由 mergePreview 的 importCommitPending/aria-disabled 守卫拦截。
  const merge = $("#btn-merge");
  if (merge && merge.isConnected) {
    if (disabled) merge.setAttribute("aria-disabled", "true");
    else merge.removeAttribute("aria-disabled");
  }
  ["#btn-clear-ocr", "#btn-pick-file"].forEach((sel) => {
    const el = $(sel);
    if (el && el.isConnected) el.disabled = disabled;
  });
  const pickBtn = $("#btn-pick");
  if (pickBtn && pickBtn.isConnected) pickBtn.disabled = disabled || !IS_TAURI;
  document
    .querySelectorAll("#ocr-rows input[data-i], #ocr-rows input[data-review]")
    .forEach((inp) => {
      inp.disabled = disabled;
    });
  document.querySelectorAll("#ocr-rows button[data-del]").forEach((b) => {
    b.disabled = disabled;
  });
}

async function mergePreview() {
  const notice = $("#import-notice");
  const btn = $("#btn-merge");
  if (importCommitPending || (btn && (btn.disabled || btn.getAttribute("aria-disabled") === "true"))) return;
  // A2：点击合并即冻结当次预览——队列执行期间改预览不影响本次提交。
  const frozenPreview = state.ocr.preview.map((r) => ({ ...r }));
  // B1：OCR 行未逐行确认时，第一次点合并只提示，不触发保存。
  const unreviewed = frozenPreview.filter((r) => r.requires_manual_review && r.reviewed !== true);
  if (unreviewed.length) {
    if (notice) notice.innerHTML = `<div class="error">还有 ${unreviewed.length} 行 OCR 结果未逐行核对。请核对代码/成本/份额并勾选「已核对」后再合并；不会自动保存识别结果。</div>`;
    scrollImportNotice();
    return;
  }
  // B-17：同一导入批次存在重复证券代码时，阻断合并并高亮提示，不静默覆盖前一行。
  const dup = HM.findDuplicateCodes(frozenPreview);
  if (dup.codes.length) {
    if (notice) {
      notice.innerHTML = `<div class="error">本批次存在重复证券代码（${esc(dup.codes.join("、"))}），请先删除或修改重复行后再合并；不会静默覆盖前一行。</div>`;
    }
    scrollImportNotice();
    document.querySelector('#import-preview .row-duplicate input[data-k="code"]')?.focus?.();
    return;
  }
  const probe = HM.mergeOcr(state.rows, frozenPreview);
  if (probe.error) {
    if (notice) notice.innerHTML = `<div class="error">${esc(probe.error)}</div>`;
    scrollImportNotice();
    return;
  }
  if (probe.added + probe.updated === 0) {
    if (notice) {
      notice.innerHTML = `<div class="error">没有可导入的有效行（代码需为 6 位数字，成本价与份额需填写完整）${probe.skipped ? `；已跳过 ${probe.skipped} 行` : ""}。</div>`;
    }
    scrollImportNotice();
    return;
  }
  if (notice) notice.innerHTML = "";
  importCommitPending = true;
  syncImportSteps();
  invalidateOcrRun();
  const btnHtml = btn ? btn.innerHTML : "";
  const hadFocus = !!btn && document.activeElement === btn;
  setImportControlsDisabled(true);
  if (btn) {
    btn.setAttribute("aria-busy", "true");
    btn.textContent = "合并中…";
  }
  try {
    // 队列执行时才基于最新 state.rows 与「冻结的输入」合并：导入不会覆盖
    // 期间的其他修改，期间改预览也不会泄入本次提交。
    await commitHoldings((rowsNow) => HM.mergeOcr(rowsNow, frozenPreview));
    // 整批入库成功：先清批次状态，再关闭工作面（关闭会销毁预览 DOM，
    // 其中包含当前按钮）；重开导入必须是空态，不能残留「未合并」。
    setOcrBatch(emptyOcrBatch());
    setOcrStatus("文件导入优先 · OCR 备用");
    closeSheet();
    renderHoldings();
  } catch (e) {
    if (notice && notice.isConnected) {
      if (isHoldingsConflictError(e)) {
        // 冲突：保留冻结前的预览与勾选，只提供重新读取；不自动合并。
        notice.innerHTML = holdingsConflictNoticeHtml();
        wireHoldingsConflictReload(notice);
      } else {
        notice.innerHTML = `<div class="error">保存失败：${esc(e)}（已填内容保留，可重试）</div>`;
      }
      scrollImportNotice();
    }
  } finally {
    importCommitPending = false;
    syncImportSteps();
    if (btn && btn.isConnected) {
      btn.removeAttribute("aria-busy");
      btn.removeAttribute("aria-disabled");
      btn.innerHTML = btnHtml || btn.textContent;
    }
    setImportControlsDisabled(false);
    // 重新仿真计数（冻结期被禁用的控件恢复后显示最新状态）
    if (notice && notice.isConnected && $("#import-preview")) renderImportResult();
    // 失败后预览重渲染会替换按钮；把焦点还给新的合并按钮，不让它落到 body。
    if (hadFocus && $("#overlay.open") && document.activeElement === document.body) {
      $("#btn-merge")?.focus();
    }
  }
}

/* ---------- 历史顶底对照（离线校准数据） ---------- */
const BACKTEST = [
  { date: "1994-07-29", label: "325点", pxPct: 0.321, volPct: 0.442, dd: 0.674, pePct: null },
  { date: "2005-06-06", label: "998点", pxPct: 0.199, volPct: 0.483, dd: 0.345, pePct: null },
  { date: "2008-10-28", label: "1664点", pxPct: 0.658, volPct: 0.642, dd: 0.702, pePct: null },
  { date: "2013-06-25", label: "1849点", pxPct: 0.379, volPct: 0.850, dd: 0.195, pePct: 0.002 },
  { date: "2019-01-04", label: "2440点", pxPct: 0.375, volPct: 0.817, dd: 0.293, pePct: 0.269 },
  { date: "2024-02-05", label: "2635点", pxPct: 0.145, volPct: 0.992, dd: 0.204, pePct: 0.109 },
  { date: "2024-09-18", label: "2689点", pxPct: 0.090, volPct: 0.117, dd: 0.143, pePct: 0.091 },
];
const TOPS = [
  { date: "2007-10-16", label: "6124点", pxPct: 1.000, volPct: 0.200, ret60: 0.564, pePct: null },
  { date: "2009-08-04", label: "3478点", pxPct: 0.897, volPct: 0.992, ret60: 0.322, pePct: null },
  { date: "2015-06-12", label: "5178点", pxPct: 0.971, volPct: 0.842, ret60: 0.444, pePct: 0.998 },
  { date: "2018-01-24", label: "3587点", pxPct: 0.898, volPct: 0.933, ret60: 0.049, pePct: 0.964 },
  { date: "2021-02-18", label: "3731点", pxPct: 0.960, volPct: 0.900, ret60: 0.098, pePct: 0.993 },
];

/* ---------- 研判 ---------- */
const RESEARCH_TABS = [
  ["valuation", "估值证据"],
  ["sentiment", "情绪量能"],
  ["structure", "结构分化"],
  ["leverage", "杠杆资金"],
  ["history", "历史案例"],
  ["checklist", "观察清单"],
];

const RESEARCH_VIEWS = [["market", "市场研判"], ["reports", "研报工作台"], ["hs300", "沪深300研究"], ["sse50", "上证50研究"], ["overseas", "海外观察"]];
const RESEARCH_SCOPES = [["market", "市场"], ["portfolio", "组合"], ["stock", "个股"]];
const EVIDENCE_STATUS = {
  available: "可用", stale: "已过期", missing: "缺失", insufficient_sample: "样本不足",
  not_applicable: "不适用", unverified: "待核对",
};
const REPORT_MODE = { deterministic: "本地研报", ai: "AI 研报", ai_degraded: "降级研报" };

function financialExample(format) {
  const identity = {
    code: "600000", market: "SH", company: "示例公司", period: "2025-12-31",
    disclosed_at: "2026-03-01", currency: "CNY", unit: "万元", scope: "consolidated",
  };
  const fields = { revenue: 100, prev_revenue: 80, net_profit: 10, prev_net_profit: 8, total_assets: 500, total_liabilities: 200 };
  if (format === "csv") {
    const row = { ...identity, ...fields };
    return Object.keys(row).join(",") + "\n" + Object.values(row).join(",");
  }
  return JSON.stringify({ ...identity, fields: Object.fromEntries(
    Object.entries(fields).map(([key, value]) => [key, { value }])
  ) }, null, 2);
}

function evidenceValue(item) {
  if (item.value == null || item.value === "") return "—";
  const value = String(item.value).trim();
  if (item.unit === "percent") return /[%％]$/.test(value) ? value : value + "%";
  if (item.unit === "percentage_point") return value.endsWith("个百分点") ? value : value + " 个百分点";
  if (item.unit === "times") return value.endsWith("倍") ? value : value + " 倍";
  if (item.unit === "CNY") return value.endsWith("元") ? value : value + " 元";
  if (item.unit === "tone") return RM.toneLabel(value);
  return value;
}

function workbenchInput(scope) {
  if (scope === "stock") return state.researchWorkbench.financial ? "" : "请先解析个股财报。";
  if (scope === "market") return state.market ? "" : "行情可用后即可构建市场快照。";
  if (state.holdingsLoadState !== "ready" || !state.rows.length) return "请先读取或添加持仓。";
  const view = RM.effectiveSignals(state.signals, state.signalsRev, state.holdingsRev);
  return state.signalsLoading || view.stale ? "正在等待读取当前持仓的技术观察。" : "";
}

function researchWorkbenchHtml() {
  const w = state.researchWorkbench;
  const snapshot = w.snapshot;
  const report = w.bundle?.report;
  // 降级不是阻断错误：只陈述原因，不写「校验失败」（validation_errors 可能为空）。
  const degradationNote = RM.reportDegradationNote(report);
  const itemLabels = new Map(snapshot?.items.map((item) => [item.id, item.label]));
  const unavailable = workbenchInput(w.scope);
  const busyAttr = busyAttrs(w.busy);
  const buildDisabledAttr = w.busy ? busyAttr : unavailable ? ' aria-disabled="true"' : "";
  const finSaveDisabledAttr = w.busy ? busyAttr : !w.financial ? ' aria-disabled="true"' : "";
  const actionAttrs = (cmd, normal = busyAttr) => (researchActionPolicy(cmd).blocked ? researchBlockedAttr(cmd) : normal);
  return `<section id="research-workbench" class="research-workbench" data-render-form aria-label="研报工作台" aria-busy="${w.busy}">
    <div class="workbench-toolbar">
      <div class="workbench-scope" role="group" aria-label="研报范围">
        ${RESEARCH_SCOPES.map(([key, label]) => `<button type="button" data-rw-scope="${key}"
          aria-pressed="${w.scope === key}" class="btn btn-ghost">${label}</button>`).join("")}
      </div>
      <div class="workbench-actions">
        <button type="button" class="btn btn-ghost" id="rw-import"${actionAttrs("import_research_bundle")}>${icon("upload")}${researchButtonLabel("import_research_bundle", "导入研报")}</button>
        <button type="button" class="btn ${snapshot ? "btn-ghost" : "btn-primary"}" id="rw-build"${actionAttrs("build_research_snapshot", buildDisabledAttr)}>${researchButtonLabel("build_research_snapshot", "构建快照")}</button>
        ${snapshot ? `<button type="button" class="btn btn-primary" id="rw-generate"${actionAttrs("generate_research_report")}>${icon("sparkle")}${researchButtonLabel("generate_research_report", "生成研报")}</button>` : ""}
        <input type="file" id="rw-import-file" accept=".json,application/json" hidden>
      </div>
    </div>
    <ol class="workbench-steps" aria-label="研报步骤">
      ${[
        ["1 选范围", snapshot ? "done" : "current"],
        ["2 证据快照", snapshot ? "done" : "next"],
        ["3 生成", report ? "done" : snapshot ? "current" : "next"],
        ["4 核对引用", report ? "current" : "next"],
        ["5 保存/导出", "next"],
      ].map(([label, step]) => `<li data-state="${step}"${step === "current" ? ' aria-current="step"' : ""}>${label}</li>`).join("")}
    </ol>
    <div class="rs-note ai-outbound-note" id="rw-ai-outbound">${esc(RM.aiOutboundNote())}</div>
    <p class="rw-status${w.statusError ? " err" : ""}" id="rw-status" role="status" aria-live="polite">${esc(w.status || unavailable)}</p>

    ${w.scope === "stock" ? `<section class="workbench-panel rw-fin" aria-labelledby="rw-fin-heading">
      <div class="section-head"><h2 id="rw-fin-heading">个股财报</h2>
        <label class="workbench-format" for="rw-fin-format">格式
          <select id="rw-fin-format"><option value="json"${w.financialFormat === "json" ? " selected" : ""}>JSON</option><option value="csv"${w.financialFormat === "csv" ? " selected" : ""}>CSV</option></select>
        </label>
      </div>
      <div class="workbench-actions">
        <label class="sr-only" for="rw-fin-code">股票代码</label>
        <input id="rw-fin-code" type="text" inputmode="numeric" maxlength="6" placeholder="股票代码（如 600519）" value="${esc(w.stockCode || "")}">
        <button type="button" class="btn btn-ghost btn-sm" id="rw-fin-fetch"${actionAttrs("fetch_stock_financials")}>${researchButtonLabel("fetch_stock_financials", "自动拉取近 5 年财报")}</button>
      </div>
      <label class="sr-only" for="rw-fin-text">财报文本</label>
      <textarea id="rw-fin-text" spellcheck="false" placeholder="粘贴财报文本，保留报告期、币种和单位。">${esc(w.financialText)}</textarea>
      <details class="workbench-example"><summary>查看输入示例</summary>
        <pre id="rw-fin-example">${esc(financialExample(w.financialFormat))}</pre>
      </details>
      <div class="workbench-footer">
        <p class="rw-fin-result" id="rw-fin-result">${w.financial
          ? esc([w.financial.company, w.financial.period, w.financial.unit, w.financial.scope === "consolidated" ? "合并报表" : "母公司报表"].filter(Boolean).join(" · "))
          : ""}</p>
        <button type="button" class="btn btn-ghost" id="rw-fin-parse"${actionAttrs("parse_financial_text")}>${researchButtonLabel("parse_financial_text", "解析并核对")}</button>
        <button type="button" class="btn btn-ghost" id="rw-fin-save"${actionAttrs("save_financial_report", finSaveDisabledAttr)}>${researchButtonLabel("save_financial_report", "保存财报")}</button>
      </div>
    </section>` : ""}

    ${snapshot ? `<div class="workbench-grid" id="rw-result">
      <section class="workbench-panel" aria-labelledby="rw-evidence-heading">
        <div class="section-head">
          <div><h2 id="rw-evidence-heading">证据</h2>
            <p class="section-meta">${finiteNumber(snapshot.coverage?.available) ?? 0} 条可用 · ${Array.isArray(snapshot.gaps) ? snapshot.gaps.length : 0} 项缺口</p>
          </div>
          <button type="button" class="btn btn-ghost btn-sm" id="rw-pack"${actionAttrs("export_evidence_pack")}>${researchButtonLabel("export_evidence_pack", "导出证据包")}</button>
        </div>
        <div class="rw-evidence" tabindex="0" role="region" aria-label="证据条目，可滚动">
          ${snapshot.items.length ? snapshot.items.map((item) => `<article class="rw-ev" data-ev-id="${esc(item.id)}" tabindex="-1">
            <div class="rw-ev-main"><h3>${esc(item.label)}</h3><b class="num">${esc(evidenceValue(item))}</b></div>
            <div class="rw-ev-meta">${esc(item.as_of || "日期未知")} · ${esc(item.source || "来源未知")} · ${esc(EVIDENCE_STATUS[item.status] || "状态未知")}</div>
            ${item.window || item.sample != null || (item.reason && item.reason !== "OK") ? `<div class="rw-ev-meta">${esc([item.window, item.sample != null ? `${item.sample} 个样本` : "", item.reason === "OK" ? "" : item.reason].filter(Boolean).join(" · "))}</div>` : ""}
          </article>`).join("") : `<p class="workbench-empty">这份快照暂无证据条目。</p>`}
        </div>
        <p class="workbench-id">快照 <code>${esc(snapshot.id)}</code></p>
      </section>
      <section class="workbench-panel" aria-labelledby="rw-report-heading">
        <div class="section-head"><h2 id="rw-report-heading">研报</h2>
          ${report ? `<div class="workbench-actions">
            <button type="button" class="btn btn-ghost btn-sm" id="rw-save"${actionAttrs("save_research_bundle")}>${researchButtonLabel("save_research_bundle", "保存")}</button>
            <button type="button" class="btn btn-ghost btn-sm" id="rw-export"${actionAttrs("export_research_bundle")}>${researchButtonLabel("export_research_bundle", "导出")}</button>
          </div>` : ""}
        </div>
        ${report ? `<div class="rw-report">
          <p class="section-meta">${esc(REPORT_MODE[report.mode] || "已导入研报")}</p>
          ${degradationNote ? `<p class="rs-note" id="rw-degradation">${esc(degradationNote)}</p>` : ""}
          <h3>${esc(report.title)}</h3>
          <p>${esc(report.overview)}</p>
          <ul>${report.findings.map((finding) => `<li>${esc(finding.text)}
            ${finding.evidence_ids.length ? `<span class="rw-references">${finding.evidence_ids.map((id) => {
              const label = itemLabels.get(id) || "查看引用";
              return `<button type="button" class="rw-ref" data-rw-ref="${esc(id)}" aria-label="定位证据 ${esc(label)}">${esc(label)}</button>`;
            }).join("")}</span>` : ""}
          </li>`).join("")}</ul>
          ${report.gaps.length ? `<p class="rs-note">缺口：${esc(report.gaps.join("；"))}</p>` : ""}
          ${report.validation_errors.length ? `<p class="rs-note err">校验：${esc(report.validation_errors.join("；"))}</p>` : ""}
          <p class="rs-note">${esc(report.disclaimer)}</p>
        </div>` : `<p class="workbench-empty">证据已冻结。生成研报后，可在这里核对内容和引用。</p>`}
      </section>
    </div>` : `<div class="workbench-empty workbench-start"><h2>证据快照</h2><p>构建当前范围的证据快照，或导入已有研报。</p></div>`}
  </section>`;
}

function wireResearchWorkbench() {
  const w = state.researchWorkbench;
  const renderAndFocus = (id) => {
    if (currentPage !== "research" || state.researchMode !== "reports") return;
    renderResearch();
    if (id) document.getElementById(id)?.focus({ preventScroll: true });
  };
  const discardSnapshot = () => {
    w.snapshot = null;
    w.bundle = null;
  };
  const changeStatus = (text, error = false) => {
    w.status = text;
    w.statusError = error;
    const node = $("#rw-status");
    if (node) {
      node.textContent = text;
      node.classList.toggle("err", error);
    }
  };
  const blockedByDesktopOnly = (cmd) => {
    const policy = researchActionPolicy(cmd);
    if (!policy.blocked) return false;
    changeStatus(policy.label + "：该操作依赖本机文件或研报写盘，请在桌面版使用。", true);
    return true;
  };
  const run = async (message, action, apply) => {
    if (w.busy) return;
    const seq = ++w.seq;
    const focusId = document.activeElement?.id;
    w.busy = true;
    changeStatus(message);
    $("#research-workbench")?.setAttribute("aria-busy", "true");
    $("#research-workbench")?.querySelectorAll(".workbench-actions button, .workbench-footer button").forEach((button) => {
      setBusyButton(button, true);
    });
    try {
      const result = await action();
      if (seq === w.seq) apply(result);
    } catch (error) {
      if (seq === w.seq) changeStatus(String(error), true);
    } finally {
      if (seq === w.seq) {
        w.busy = false;
        $("#research-workbench")?.setAttribute("aria-busy", "false");
        $("#research-workbench")?.querySelectorAll(".workbench-actions button, .workbench-footer button").forEach((button) => {
          setBusyButton(button, false);
        });
        renderAndFocus(focusId);
      }
    }
  };

  document.querySelectorAll("[data-rw-scope]").forEach((button) => button.addEventListener("click", () => {
    if (w.scope === button.dataset.rwScope) return;
    w.seq += 1;
    w.busy = false;
    w.scope = button.dataset.rwScope;
    discardSnapshot();
    changeStatus("");
    renderResearch();
    document.querySelector(`[data-rw-scope="${w.scope}"]`)?.focus({ preventScroll: true });
  }));
  $("#rw-build")?.addEventListener("click", () => {
    if (w.busy) return;
    if (blockedByDesktopOnly("build_research_snapshot")) return;
    const unavailable = workbenchInput(w.scope);
    if (unavailable) { changeStatus(unavailable); return; }
    const rev = state.holdingsRev;
    run("正在构建证据快照…", () => inv("build_research_snapshot", {
      scope: w.scope,
      market: state.market || null,
      holdings: w.scope === "portfolio" ? RM.effectiveSignals(state.signals, state.signalsRev, rev).signals : [],
      financial: w.scope === "stock" ? w.financial : null,
    }), (snapshot) => {
      if (w.scope === "portfolio" && state.holdingsRev !== rev) {
        changeStatus("持仓已更改，请重建快照。", true);
        return;
      }
      w.snapshot = snapshot;
      w.bundle = null;
      changeStatus("已冻结当前证据。");
    });
  });
  $("#rw-generate")?.addEventListener("click", () => {
    if (blockedByDesktopOnly("generate_research_report")) return;
    if (!w.snapshot) return;
    run("正在生成研报…",
      () => inv("generate_research_report", { snapshot: w.snapshot, scope: w.scope }),
      (bundle) => {
        w.bundle = bundle;
        changeStatus("研报已生成，可核对引用。");
      });
  });
  $("#rw-save")?.addEventListener("click", () => {
    if (blockedByDesktopOnly("save_research_bundle")) return;
    if (!w.bundle) return;
    run("正在保存研报…",
      () => inv("save_research_bundle", { bundle: w.bundle }), (path) => changeStatus("已保存至 " + path));
  });
  $("#rw-export")?.addEventListener("click", () => {
    if (blockedByDesktopOnly("export_research_bundle")) return;
    if (!w.bundle) return;
    run("正在导出研报…",
      () => inv("export_research_bundle", { bundle: w.bundle }), (paths) => changeStatus("已导出至 " + paths.join(" · ")));
  });
  $("#rw-pack")?.addEventListener("click", () => {
    if (blockedByDesktopOnly("export_evidence_pack")) return;
    if (!w.snapshot) return;
    run("正在导出证据包…",
      () => inv("export_evidence_pack", { snapshot: w.snapshot }), (path) => changeStatus("证据包已导出至 " + path));
  });

  $("#rw-import")?.addEventListener("click", () => {
    if (w.busy) return;
    if (blockedByDesktopOnly("import_research_bundle")) return;
    $("#rw-import-file")?.click();
  });
  $("#rw-import-file")?.addEventListener("change", (event) => {
    const input = event.target;
    const file = input.files?.[0];
    input.value = "";
    if (blockedByDesktopOnly("import_research_bundle")) return;
    if (!file || w.busy) return;
    run("正在导入研报…", async () => inv("import_research_bundle", { text: await file.text() }), (bundle) => {
      w.bundle = bundle;
      w.snapshot = bundle.snapshot;
      if (RESEARCH_SCOPES.some(([key]) => key === bundle.snapshot.scope)) w.scope = bundle.snapshot.scope;
      changeStatus("已导入 " + bundle.report.title);
    });
  });

  const draft = $("#rw-fin-text");
  const format = $("#rw-fin-format");
  const draftChanged = () => {
    w.financialText = draft.value;
    w.financialFormat = format.value;
    if (!w.financial && !w.busy && !w.snapshot) return;
    w.seq += 1;
    w.busy = false;
    w.financial = null;
    w.metrics = null;
    discardSnapshot();
    $("#rw-result")?.setAttribute("hidden", "");
    $("#research-workbench")?.setAttribute("aria-busy", "false");
    ["#rw-build", "#rw-fin-save", "#rw-generate"].forEach((selector) => {
      const control = $(selector);
      if (control) {
        control.setAttribute("aria-disabled", "true");
        control.removeAttribute("aria-busy");
      }
    });
    ["#rw-import", "#rw-fin-parse", "#rw-fin-fetch"].forEach((selector) => {
      const control = $(selector);
      if (control) setBusyButton(control, false);
    });
    $("#rw-fin-result").textContent = "";
    changeStatus("草稿已更改，请重新解析。");
  };
  draft?.addEventListener("input", draftChanged);
  format?.addEventListener("change", () => {
    draftChanged();
    $("#rw-fin-example").textContent = financialExample(format.value);
  });
  $("#rw-fin-code")?.addEventListener("input", (event) => {
    w.stockCode = event.target.value;
  });
  $("#rw-fin-fetch")?.addEventListener("click", () => {
    const code = String($("#rw-fin-code")?.value || w.stockCode || "").trim();
    w.stockCode = code;
    if (!code) { changeStatus("请先输入 6 位股票代码。", true); return; }
    run("正在拉取多期财报…",
      () => inv("fetch_stock_financials", { code, years: 5 }), (result) => {
        w.financial = result?.latest_report || null;
        w.metrics = result?.metrics || null;
        if (w.financial) {
          w.financialFormat = "json";
          w.financialText = JSON.stringify(w.financial, null, 2);
        }
        discardSnapshot();
        const cnt = Array.isArray(result?.series?.reports) ? result.series.reports.length : 0;
        const staleTag = result?.stale ? "（已降级读取本地库）" : "";
        changeStatus(`已拉取 ${code} 共 ${cnt} 期财报${staleTag}，可构建证据快照。`);
      });
  });
  $("#rw-fin-parse")?.addEventListener("click", () => {
    if (blockedByDesktopOnly("parse_financial_text")) return;
    run("正在解析财报…",
      () => inv("parse_financial_text", { text: w.financialText, format: w.financialFormat }), (result) => {
        w.financial = result.report;
        w.metrics = result.metrics;
        discardSnapshot();
        changeStatus("财报已解析，可构建证据快照。");
      });
  });
  $("#rw-fin-save")?.addEventListener("click", () => {
    if (blockedByDesktopOnly("save_financial_report")) return;
    if (!w.financial) return;
    run("正在保存财报…",
      () => inv("save_financial_report", { report: w.financial }), (path) => changeStatus("财报已保存至 " + path));
  });

  document.querySelectorAll("[data-rw-ref]").forEach((button) => button.addEventListener("click", () => {
    const evidence = [...document.querySelectorAll("[data-ev-id]")].find((row) => row.dataset.evId === button.dataset.rwRef);
    if (evidence) {
      evidence.focus({ preventScroll: true });
      evidence.scrollIntoView({ block: "nearest", inline: "nearest" });
    } else changeStatus("这条引用在当前快照中不可用。", true);
  }));
}

function wireTabStrip(pane, selector, activate) {
  const tabs = [...pane.querySelectorAll(selector)];
  tabs.forEach((button, index) => {
    button.addEventListener("click", () => {
      activate(button);
      document.getElementById(button.id)?.focus({ preventScroll: true });
    });
    button.addEventListener("keydown", (event) => {
      let next;
      if (event.key === "ArrowRight") next = (index + 1) % tabs.length;
      else if (event.key === "ArrowLeft") next = (index - 1 + tabs.length) % tabs.length;
      else if (event.key === "Home") next = 0;
      else if (event.key === "End") next = tabs.length - 1;
      else return;
      event.preventDefault();
      tabs[next].click();
    });
  });
}

/** 研判摘要内容（只读槽位内部）；整页显式渲染与后台只读刷新共用同一模板。 */
function researchSummaryInnerHtml(model, risks) {
  return `<div class="research-summary-head">
      ${chip(model.badge, badgeToneOf(model.badge))}
      <span class="conclusion-meta">评估日 ${esc(model.evalDate || "—")} · 观察 ${model.marketObs.length} 条${model.conflicts.length ? ` · 冲突 ${model.conflicts.length} 条` : ""}</span>
      ${state.market.data_mode ? `<span class="chip chip-dim">${esc(RM.dataModeLabel(state.market.data_mode))}</span>` : ""}
      <span class="spacer"></span>
      <button class="btn btn-ghost btn-sm" id="rs-ai">${icon("sparkle")}AI 解读</button>
    </div>
    <p class="research-summary-text">${esc(model.summary)}</p>
    <details class="research-summary-details">
      <summary>风险与口径（${risks.length} 项规则${model.conflicts.length ? ` · ${model.conflicts.length} 条冲突` : ""}）</summary>
      ${model.conflicts.map((c) => `<div class="ov-risk warn">${esc(c)}</div>`).join("")}
      ${risks.length ? risks.map((r) => `<div class="ov-risk warn">【${esc(r.level)}】${esc(r.text)}</div>`).join("") : `<div class="ov-risk">各风险规则均未触发，市场处于常规波动区间。</div>`}
      <div class="rs-note">本工具只陈述证据与缺口，不提供交易建议；技术指标归入「技术观察」，与估值证据并列、互不改写。</div>
    </details>`;
}

/** 只读摘要重绘后重新绑定 AI 解读入口（按钮随只读槽位重建）。 */
function wireResearchSummaryAction() {
  $("#rs-ai")?.addEventListener("click", openAiReview);
}

/** 只读证据区重绘后重绑当前页签的动态控件（情绪页图表周期按钮/图表初始化）。 */
function wireResearchSectionBody(pane, tab) {
  if (tab !== "sentiment") return;
  pane.querySelectorAll("#idx-seg button").forEach((b) => {
    b.addEventListener("click", () => {
      state.idxPeriod = Number(b.dataset.p);
      pane.querySelectorAll("#idx-seg button").forEach((x) => {
        const active = x === b;
        x.classList.toggle("active", active);
        x.setAttribute("aria-pressed", String(active));
      });
      renderIndexChart();
    });
  });
  requestAnimationFrame(() => {
    if (currentPage !== "research" || state.researchMode !== "market" || state.researchTab !== "sentiment") return;
    renderIndexChart();
  });
}

/** 1.6.0：沪深300研究只读页签。异步加载/同步只写只读槽位，不触碰任何页面表单。 */
function hs300StatusLabel(status) {
  return ({ available: "可用", partial: "部分可用", stale: "陈旧", missing: "缺失", insufficient_sample: "样本不足" })[status] || String(status || "missing");
}

function hs300StatusMark(status) {
  const cls = status === "available" ? "ok" : status === "stale" || status === "partial" ? "no" : "na";
  return `<span class="check-item ${cls}" title="状态 ${esc(status)}"><span class="ck-ico">${status === "available" ? icon("check") : status === "missing" ? "?" : icon("alert")}</span><span class="ck-t">${esc(hs300StatusLabel(status))}</span></span>`;
}

function hs300EvidenceHtml() {
  const h = state.hs300;
  if (!h.data) {
    if (h.error) return `<div class="rs-card" role="alert"><strong>研究证据读取失败：</strong>${esc(h.error)}。页面不会代填或显示演示数字。</div>`;
    return `<div class="rs-card" role="status"><span class="spinner on" aria-hidden="true"></span> 正在读取本地沪深300研究证据…</div>`;
  }
  const ev = h.data;
  const items = Array.isArray(ev.constituents?.items) ? ev.constituents.items : [];
  const weights = Array.isArray(ev.weights?.items) ? ev.weights.items : [];
  const funds = Array.isArray(ev.etf_shares?.funds) ? ev.etf_shares.funds : [];
  const anns = Array.isArray(ev.announcements?.items) ? ev.announcements.items : [];
  const gaps = Array.isArray(ev.gaps) ? ev.gaps : [];
  const notes = Array.isArray(ev.notes) ? ev.notes : [];
  const b = ev.breadth || {};
  const fi = ev.financials_pit || {};
  const demo = ev.demo === true;
  const pct = b.above_ma200_pct == null ? "missing" : Number(b.above_ma200_pct).toFixed(2) + "%";
  const flow = (v) => v == null ? "null" : Number(v).toLocaleString("zh-CN", { maximumFractionDigits: 2 });
  const notice = demo
    ? '<div class="notice" role="status"><strong>演示/缺失状态：</strong>网页预览不读取本机 SQLite 研究库；以下全部为显式缺失，不是真实证据。</div>'
    : (h.error ? `<div class="notice" role="status">刷新失败，保留上次证据：${esc(h.error)}</div>` : "");
  const itemRows = items.slice(0, 300).map((x) => `<tr><td>${esc(x.code)}</td><td>${esc(x.effective_from)} ~ ${esc(x.effective_to || "—")}</td><td>${esc(x.announced_at || "—")}</td><td>${esc(x.observed_as_of)}</td><td>${esc(x.source)}</td></tr>`).join("");
  return `
    ${notice}
    <div class="rs-card" data-hs300-summary>
      <div class="page-sub">证据日 as_of：<strong>${esc(ev.as_of)}</strong> · 知识截止 knowledge_cutoff：<strong>${esc(ev.knowledge_cutoff)}</strong> · 生成：${esc(ev.generated_at)} ${demo ? " · 演示" : ""}</div>
      <div class="check-grid" style="display:grid;grid-template-columns:repeat(auto-fit,minmax(210px,1fr));gap:8px;margin-top:8px">
        <div class="hs300-row">成分：${hs300StatusMark(ev.constituents?.status)} <span class="hs300-meta">count=${Number(ev.constituents?.count || 0)} · coverage_start=${esc(ev.constituents?.coverage_start || "missing")} · reason=${esc(ev.constituents?.reason || "—")}</span></div>
        <div class="hs300-row">权重：${hs300StatusMark(ev.weights?.status)} <span class="hs300-meta">weight_as_of=${esc(ev.weights?.weight_as_of || "missing")} · ${Number(ev.weights?.weighted_count || 0)}/${Number(ev.weights?.count || 0)} · reason=${esc(ev.weights?.reason || "—")}</span></div>
        <div class="hs300-row">广度：${hs300StatusMark(b.status)} <span class="hs300-meta">above_ma200_pct=${esc(pct)} · eligible/expected=${Number(b.eligible_count || 0)}/${Number(b.expected_count || 0)} · missing=${Number(b.missing_count || 0)}</span></div>
        <div class="hs300-row">ETF 份额：${hs300StatusMark(ev.etf_shares?.status)} <span class="hs300-meta">深市：${esc(ev.etf_shares?.szse_status || "missing")}（${esc(ev.etf_shares?.szse_reason || "—")}）</span></div>
        <div class="hs300-row">公告元数据：${hs300StatusMark(ev.announcements?.status)} <span class="hs300-meta">count=${Number(ev.announcements?.count || 0)} · reason=${esc(ev.announcements?.reason || "—")}</span></div>
        <div class="hs300-row">财报 PIT：${hs300StatusMark(fi.status)} <span class="hs300-meta">coverage_start=${esc(fi.coverage_start || "missing")} · partial=${fi.coverage_partial ? "true" : "false"} · reason=${esc(fi.reason || "—")}</span></div>
      </div>
    </div>
    <div class="rs-card" data-hs300-breadth>
      <h3>广度（${esc(b.method_version || "hs300-ma200-v1")}）</h3>
      <p><strong>沪深300 成分等权 % above MA200：${esc(pct)}</strong>；status=${esc(b.status || "missing")}；eligible/expected=${Number(b.eligible_count || 0)}/${Number(b.expected_count || 0)}；above_count=${b.above_count == null ? "missing" : esc(String(b.above_count))}；missing_count=${Number(b.missing_count || 0)}。</p>
      <p class="page-sub">trade_date=${esc(b.trade_date || "missing")} · latest_available_trade_date=${esc(b.latest_available_trade_date || "—")} · source=${esc(b.source || "—")} · reason=${esc(b.reason || "—")}。东财前复权 fqt=1，每只 ≥200 个有效收盘样本；缺失不计入分母、不当作未站上；全市场 A 股广度保持 missing。</p>
    </div>
    <div class="rs-card" data-hs300-etf>
      <h3>ETF 份额与份额变动估算</h3>
      <p class="page-sub">${esc(ev.etf_shares?.note || "份额变动估算，非官方净流入")}；整体 status=${esc(ev.etf_shares?.status || "missing")}；reason=${esc(ev.etf_shares?.reason || "—")}；深市 status=missing（未确认可用官方源）。</p>
      ${funds.map((f) => `<div class="hs300-meta-block"><strong>${esc(f.fund_code)}</strong> · status=${esc(f.status)} · date=${esc(f.trade_date || "missing")} · 份额(万份)=${esc(f.total_shares_10k == null ? "missing" : String(f.total_shares_10k))} · share_delta_10k=${esc(f.share_delta_10k == null ? "null" : String(f.share_delta_10k))} · 当日单位净值=${f.unit_nav == null ? "missing" : esc(String(f.unit_nav))} · nav_date=${esc(f.nav_date || "missing")} · estimated_net_flow_cny=${flow(f.estimated_net_flow_cny)} · reason=${esc(f.reason || "—")}</div>`).join("") || '<p class="page-sub">无基金记录（missing）。</p>'}
    </div>
    <div class="rs-card" data-hs300-announcements>
      <h3>公告元数据（opt-in；不抓 PDF 正文）</h3>
      <p>status=${esc(ev.announcements?.status || "missing")} · count=${Number(ev.announcements?.count || 0)} · knowledge_cutoff=${esc(ev.announcements?.knowledge_cutoff || ev.knowledge_cutoff)} · reason=${esc(ev.announcements?.reason || "—")}</p>
      ${anns.slice(0, 10).map((a) => `<div class="hs300-meta-block">${esc(a.announcement_at)} · ${esc(a.security_code)} · ${esc(a.title)} · id=${esc(a.announcement_id)} · size=${a.adjunct_size == null ? "missing" : esc(String(a.adjunct_size))} · url=${esc(a.adjunct_url || "missing")} · hash=${esc(a.hash || "—")}</div>`).join("")}
    </div>
    <div class="rs-card" data-hs300-financials>
      <h3>财报严格 PIT 版本（schema v3）</h3>
      <p>status=${esc(fi.status || "missing")} · sample=${esc(fi.sample_code || "—")} · reports_count=${Number(fi.reports_count || 0)} · latest_disclosed_at=${esc(fi.latest_disclosed_at || "missing")} · coverage_start=${esc(fi.coverage_start || "missing")} · knowledge_cutoff=${esc(fi.knowledge_cutoff || ev.knowledge_cutoff)} · coverage_partial=${fi.coverage_partial ? "true" : "false"} · reason=${esc(fi.reason || "—")}</p>
      <p class="page-sub">v3 版本历史起点之前被 v2 覆盖的旧版本不可恢复，对应 cutoff 必须显示 PIT_PARTIAL_RESTATEMENTS_BEFORE_V3；默认展示仍取最新可用版本。</p>
    </div>
    <div class="rs-card" data-hs300-details>
      <details><summary>成分快照明细（${items.length} 条）</summary>
        ${items.length ? `<div class="table-scroll"><table><thead><tr><th>代码</th><th>生效区间</th><th>公告日</th><th>观测日</th><th>来源</th></tr></thead><tbody>${itemRows}</tbody></table></div>` : '<p class="page-sub">无成分记录（missing）。</p>'}
      </details>
      <details><summary>权重快照明细（${weights.length} 条；weight_as_of=${esc(ev.weights?.weight_as_of || "missing")}）</summary>
        ${weights.length ? `<div class="table-scroll"><table><thead><tr><th>代码</th><th>权重</th><th>weight_as_of</th><th>observed_as_of</th></tr></thead><tbody>${weights.slice(0, 300).map((w) => `<tr><td>${esc(w.code)}</td><td>${w.weight == null ? "missing" : esc(String(w.weight))}</td><td>${esc(w.weight_as_of)}</td><td>${esc(w.observed_as_of)}</td></tr>`).join("")}</tbody></table></div>` : '<p class="page-sub">无权重记录（missing）。</p>'}
      </details>
    </div>
    <div class="rs-card" data-hs300-gaps>
      <h3>数据健康与缺口</h3>
      <ul>${gaps.length ? gaps.map((g) => `<li>${esc(g)}</li>`).join("") : "<li>无显式缺口</li>"}</ul>
      <ul class="page-sub">${notes.map((n) => `<li>${esc(n)}</li>`).join("")}</ul>
    </div>`;
}

function wireHs300Research() {
  $("#hs300-sync")?.addEventListener("click", syncHs300Research);
}

function updateHs300ReadOnly() {
  if (currentPage !== "research" || state.researchMode !== "hs300") return;
  const el = $("#hs300-research-readonly");
  if (!el) return;
  writeReadOnlyHtml(el, hs300EvidenceHtml());
}

async function loadHs300Research() {
  const seq = ++state.hs300.seq;
  state.hs300.loading = true;
  updateHs300ReadOnly();
  try {
    const data = await inv("get_hs300_research", {});
    if (seq !== state.hs300.seq) return;
    if (currentPage !== "research" || state.researchMode !== "hs300") return;
    state.hs300.data = data;
    state.hs300.error = null;
    state.hs300.loaded = true;
    updateHs300ReadOnly();
  } catch (e) {
    if (seq !== state.hs300.seq) return;
    state.hs300.error = String(e);
    updateHs300ReadOnly();
  } finally {
    if (seq === state.hs300.seq) {
      state.hs300.loading = false;
      updateHs300ReadOnly();
    }
  }
}

async function syncHs300Research() {
  if (state.hs300.syncing) return;
  state.hs300.syncing = true;
  state.hs300.syncMsg = "正在手动同步 CSIndex / SSE / 广度（仅本地写入；失败不会代填）…";
  const setStatus = (msg) => {
    state.hs300.syncMsg = msg;
    const node = $("#hs300-sync-status");
    if (node) node.textContent = msg;
  };
  const btn = $("#hs300-sync");
  if (btn) { btn.setAttribute("aria-busy", "true"); btn.setAttribute("aria-disabled", "true"); }
  setStatus(state.hs300.syncMsg);
  try {
    const rep = await inv("sync_research_data", { scope: "hs300" });
    const failed = (rep && Array.isArray(rep.results) ? rep.results : []).filter((r) => !r.ok);
    setStatus(rep && rep.ok ? `同步完成（as_of ${rep.as_of || "—"}）；正在刷新只读证据。` : `同步存在失败/缺失（${failed.length} 项）；正在刷新只读证据。`);
    await loadHs300Research();
  } catch (e) {
    setStatus(`同步失败：${String(e)}（保留既有本地证据，不代填）`);
  } finally {
    state.hs300.syncing = false;
    const b = $("#hs300-sync");
    if (b) { b.removeAttribute("aria-busy"); b.removeAttribute("aria-disabled"); }
  }
}

/*** T3：研判页后台只读刷新。研报工作台是表单区（含 textarea/select/input），永不在后台重绘。 */
/** 1.6.x：上证50研究只读子页签。只读槽位与手工 CSV 表单分开；后台刷新不触碰表单。 */
function sse50ConclusionClass(c) {
  return c === "值得研究" ? "ok" : c === "不在能力圈" ? "na" : "no";
}

function sse50FactHtml(f) {
  const cls = f.status === "available" ? "ok" : f.status === "not_applicable" ? "na" : "no";
  const reason = f.reason ? " <code>" + esc(f.reason) + "</code>" : "";
  const ref = f.reference ? " · 参考 " + esc(f.reference) : "";
  const asOf = f.as_of ? " · as_of " + esc(f.as_of) : "";
  const source = f.source ? " · 来源 " + esc(f.source) : "";
  const msg = f.message ? '<div class="sse50-fact-note">' + esc(f.message) + "</div>" : "";
  return '<div class="sse50-fact ' + cls + '" data-sse50-fact="' + esc(f.key) + '" data-status="' + esc(f.status) + '"><div class="sse50-fact-main"><strong>' + esc(f.label) + "</strong>：" + esc(f.value) + reason + ref + asOf + source + "</div>" + msg + "</div>";
}

function sse50GapsHtml(gaps) {
  if (!gaps || !gaps.length) return '<div class="page-sub">暂无显式缺口</div>';
  return "<ul>" + gaps.map(function (g) {
    return "<li><code>" + esc(g.field) + "</code> · <code>" + esc(g.reason) + "</code>：" + esc(g.message) + "</li>";
  }).join("") + "</ul>";
}

function sse50CardHtml(card) {
  const facts = (card.facts || []).map(sse50FactHtml).join("");
  const gapBlock = (card.gaps || []).length ? '<div class="rs-card-head"><span class="rs-card-title">缺口与原因码</span></div>' + sse50GapsHtml(card.gaps) : "";
  const notes = (card.notes || []).map(function (n) { return "<div>" + esc(n) + "</div>"; }).join("");
  return '<section class="rs-card" data-sse50-card="' + esc(card.kind || "") + '" data-conclusion="' + esc(card.conclusion || "") + '">' +
    '<div class="rs-card-head"><span class="rs-card-title">' + esc(card.title || "") + '</span><span class="chip ' + sse50ConclusionClass(card.conclusion) + '">' + esc(card.conclusion || "") + "</span></div>" +
    (facts ? '<div class="check-list">' + facts + "</div>" : "") + gapBlock +
    (notes ? '<div class="rs-note">' + notes + "</div>" : "") + "</section>";
}

function sse50PickerHtml() {
  const s = state.sse50;
  const ev = s.data;
  if (!ev) return "";
  const list = Array.isArray(ev.constituents) ? ev.constituents : [];
  const countBy = {};
  list.forEach(function (c) { countBy[c.industry_template] = (countBy[c.industry_template] || 0) + 1; });
  const templateSummary = (ev.templates || []).map(function (t) { return t.label + " " + (countBy[t.label] || 0); }).join(" · ");
  const buttons = list.map(function (c) {
    const active = c.code === ev.selected_code;
    return '<button type="button" class="btn btn-sm ' + (active ? "btn-primary" : "btn-ghost") + '" data-sse50-code="' + esc(c.code) + '" aria-pressed="' + (active ? "true" : "false") + '">' + esc(c.code) + " " + esc(c.name) + " · " + esc(c.industry_template) + "</button>";
  }).join("");
  return '<div class="rs-card" data-sse50-list><div class="rs-card-head"><span class="rs-card-title">上证50 静态名单（' + list.length + " 只）</span><span class=\"rs-card-sub\">" + esc(templateSummary || "暂无模板计数") + (countBy["待归类"] ? " · 待归类 " + countBy["待归类"] : "") + '</span></div><div class="page-sub">点击证券查看四张只读研究卡；名单只随仓库人工更新，不自动改变。</div>' + (buttons ? '<div style="display:flex;flex-wrap:wrap;gap:6px;margin-top:8px">' + buttons + "</div>" : '<div class="ov-empty">演示/缺失状态：本地静态名单不可用。</div>') + "</div>";
}

function updateSse50PickerUi() {
  const slot = $("#sse50-picker-slot");
  if (!slot) return;
  const ev = state.sse50.data;
  const existingBtns = slot.querySelectorAll ? Array.from(slot.querySelectorAll("[data-sse50-code]")) : [];
  if (ev && existingBtns.length && existingBtns.length === (ev.constituents || []).length) {
    existingBtns.forEach((btn) => {
      const active = btn.dataset?.sse50Code === ev.selected_code;
      btn.classList?.toggle("btn-primary", active);
      btn.classList?.toggle("btn-ghost", !active);
      btn.setAttribute?.("aria-pressed", active ? "true" : "false");
    });
    return;
  }
  slot.innerHTML = sse50PickerHtml();
}

function sse50EvidenceHtml() {
  const s = state.sse50;
  if (!s.data) {
    if (s.error) return '<div class="rs-card" role="alert"><strong>上证50研究证据读取失败：</strong>' + esc(s.error) + "。页面不会代填或显示演示数字。</div>";
    return '<div class="rs-card" role="status"><span class="spinner on" aria-hidden="true"></span> 正在读取本地上证50研究证据…</div>';
  }
  const ev = s.data;
  const stock = ev.stock || {};
  const cards = stock.cards || {};
  const pit = stock.financials || {};
  const refreshNote = s.error ? '<div class="notice" role="status">刷新失败，保留上次证据：' + esc(s.error) + "</div>" : "";
  const demoNotice = ev.demo ? '<div class="notice" role="status"><strong>演示/缺失状态：</strong>网页预览不读取本机 SQLite 与静态名单；以下为显式缺失，不是真实证据。</div>' : "";
  const pitText = "schema v3 财报：" + esc(pit.status || "missing") + " · 可见版本 " + Number(pit.reports_count || 0) + " 条 · 年报期数 " + Number(pit.annual_reports_used || 0) + " · 最近披露 " + esc(pit.latest_disclosed_at || "暂无") + " · v3 覆盖起点 " + esc(pit.coverage_start || "暂无") + " · coverage_partial=" + (pit.coverage_partial ? "true" : "false") + (pit.coverage_reason ? " · " + esc(pit.coverage_reason) : "");
  const templateLabel = stock.industry_template || "待归类";
  const templateHint = stock.template_known ? templateLabel : templateLabel + "（未映射五类模板）";
  return refreshNote + demoNotice +
    '<div class="rs-card" data-sse50-summary>' +
      '<div class="page-sub">上证50研究只读证据 · 规则 ' + esc(ev.rule_version || "sse50-card/v1") + " · as_of <strong>" + esc(ev.as_of || "—") + "</strong> · knowledge_cutoff <strong>" + esc(ev.knowledge_cutoff || "—") + "</strong> · 生成 " + esc(ev.generated_at || "—") + (ev.demo ? " · 演示" : "") + "</div>" +
      "<p><strong>" + esc(stock.name || "—") + "（" + esc(stock.code || ev.selected_code || "—") + "）</strong> · 行业模板：" + esc(templateHint) + " · 名单快照 " + esc(ev.universe_as_of || "—") + " · 来源：" + esc(stock.universe_source_note || "—") + "</p>" +
      "<p class=\"page-sub\">" + pitText + "</p>" +
      '<p class="page-sub">规则版本 ' + esc(ev.rule_version || "sse50-card/v1") + " · 名单来源：中证指数官网 000016cons.xls 2026-12-16 快照；五类模板为展示与证据筛选器，不产生统一结论分数。</p>" +
    "</div>" +
    '<div class="rs-grid" data-sse50-cards>' + sse50CardHtml(cards.quality || {}) + sse50CardHtml(cards.valuation || {}) + sse50CardHtml(cards.risk || {}) + sse50CardHtml(cards.gap || {}) + "</div>" +
    '<div class="sample-note">只读研究卡仅陈列本地事实与显式缺口；不联网抓取实时估值、不自动更新名单、不构成投资建议。缺失值显示「暂无」并附原因码；模板规则版本 ' + esc(ev.rule_version || "sse50-card/v1") + "。</div>";
}

function sse50PreviewResultHtml() {
  const s = state.sse50;
  if (s.previewError) return '<div class="notice" role="alert"><strong>校验失败：</strong>' + esc(s.previewError) + "</div>";
  if (!s.preview) return '<div class="page-sub">尚未预览：选择 CSV 后先执行 dry-run 校验；dry-run 不写库。仅支持桌面版。</div>';
  const pv = s.preview;
  const actions = { insert: "新增报告期", new_version: "新增披露版本", update_same_version: "更新同披露日版本" };
  const errors = (pv.errors || []).length ? '<div class="notice" role="alert"><strong>逐行错误（整批不可导入）：</strong><ul>' + pv.errors.map(function (e) {
    return "<li>第 " + esc(e.row) + " 行 · " + esc(e.stock_code || "—") + " · " + esc(e.field) + " · <code>" + esc(e.reason) + "</code>：" + esc(e.message) + "</li>";
  }).join("") + "</ul></div>" : "";
  const rows = (pv.rows || []).map(function (r) {
    return "<tr><td>" + esc(r.row) + "</td><td>" + esc(r.stock_code) + " " + esc(r.name) + "</td><td>" + esc(r.period_end) + "</td><td>" + esc(r.disclosed_at) + "</td><td>" + esc(r.report_type) + "</td><td>" + esc(r.unit) + "</td><td>" + esc(actions[r.action] || r.action || "—") + "</td></tr>";
  }).join("");
  const table = rows ? '<div style="overflow:auto"><table><thead><tr><th>行</th><th>证券</th><th>报告期</th><th>披露日</th><th>类型</th><th>单位</th><th>版本差异</th></tr></thead><tbody>' + rows + "</tbody></table></div>" : "";
  return '<div class="page-sub" data-sse50-preview-summary>总行 ' + Number(pv.total_rows || 0) + " · 有效 " + Number(pv.valid_rows || 0) + " · 错误行 " + Number(pv.error_rows || 0) + " · <strong>" + (pv.can_import ? "可确认导入" : "整批拒绝（修正后重试）") + "</strong></div>" + errors + table;
}

function sse50ImportFormHtml() {
  const s = state.sse50;
  const message = s.importMessage || (s.importName ? "已选择 " + s.importName : "尚未选择 CSV 文件");
  return '<section class="rs-card" id="sse50-import-form" data-render-form aria-label="上证50手工财报CSV导入">' +
    '<div class="rs-card-head"><span class="rs-card-title">手工财报 CSV 导入</span><span class="rs-card-sub">仅桌面版 · 先 dry-run 后确认</span></div>' +
    '<p class="page-sub">固定 15 列：' + esc((RM.SSE50_FINANCIAL_COLUMNS || ["stock_code","period_end","disclosed_at","report_type","currency","unit","revenue","net_profit","operating_cash_flow","capex","equity","total_liabilities","total_shares","dividend_per_share","roe"]).join(", ")) + "。披露日必须合法且不早于报告期末；按 disclosed_at 保留版本/PIT。仅导入上证50静态名单内证券。</p>" +
    '<div class="setting-actions" style="margin-top:8px"><input type="file" id="sse50-file" accept=".csv,text/csv" aria-label="选择上证50财报 CSV"' + (researchActionPolicy("import_sse50_financials_csv").blocked ? ' disabled aria-disabled="true"' : "") + '><button type="button" class="btn btn-ghost btn-sm" id="sse50-preview-btn"' + actionAttrs("preview_sse50_financials_csv") + ">" + researchButtonLabel("preview_sse50_financials_csv", "预览校验") + '</button><button type="button" class="btn btn-primary btn-sm" id="sse50-import-btn"' + actionAttrs("import_sse50_financials_csv") + ">" + researchButtonLabel("import_sse50_financials_csv", "确认导入") + "</button></div>" +
    '<div class="page-sub" id="sse50-import-status" role="status" aria-live="polite">' + esc(message) + "</div>" +
    '<div id="sse50-preview-result">' + sse50PreviewResultHtml() + "</div>" +
    '<div class="rs-note">数据全程本机处理：dry-run 只读校验不写库；确认导入整批事务写入 schema v3（任何行错误整批拒绝）；不发起网络请求。</div></section>';
}

function updateSse50ImportUi() {
  const s = state.sse50;
  const status = $("#sse50-import-status");
  if (status) status.textContent = s.importMessage || (s.importName ? "已选择 " + s.importName : "尚未选择 CSV 文件");
  const result = $("#sse50-preview-result");
  if (result) result.innerHTML = sse50PreviewResultHtml();
  const pbtn = $("#sse50-preview-btn");
  const ibtn = $("#sse50-import-btn");
  const finput = $("#sse50-file");
  const busy = s.importBusy || s.importing;
  if (pbtn) setBusyButton(pbtn, busy);
  if (ibtn) setBusyButton(ibtn, busy);
  if (finput) {
    const blocked = researchActionPolicy("import_sse50_financials_csv").blocked;
    finput.disabled = busy || blocked;
    finput.setAttribute("aria-disabled", busy || blocked ? "true" : "false");
  }
}

function wireSse50Research() {
  const blockedByDesktopOnly = (cmd) => {
    const policy = researchActionPolicy(cmd);
    if (!policy.blocked) return false;
    state.sse50.importMessage = policy.label + "：该操作依赖本机 CSV 文件与财报写盘，请在桌面版使用。";
    state.sse50.previewError = state.sse50.importMessage;
    updateSse50ImportUi();
    return true;
  };
  $("#sse50-picker-slot")?.addEventListener("click", (event) => {
    const button = event.target && event.target.closest ? event.target.closest("[data-sse50-code]") : null;
    if (!button || state.sse50.loading) return;
    const code = button.dataset.sse50Code;
    if (!code || (state.sse50.data && state.sse50.data.selected_code === code)) return;
    loadSse50Research(code);
  });
  $("#sse50-file")?.addEventListener("change", async (event) => {
    const input = event.target;
    const file = input.files && input.files[0];
    input.value = "";
    if (!file || state.sse50.importBusy || state.sse50.importing) return;
    const fileSeq = (state.sse50.fileSeq = (state.sse50.fileSeq || 0) + 1);
    state.sse50.previewSeq = (state.sse50.previewSeq || 0) + 1;
    state.sse50.preview = null;
    state.sse50.previewText = "";
    state.sse50.previewError = "";
    if (file.size > 2 * 1024 * 1024) {
      state.sse50.importName = file.name;
      state.sse50.importText = "";
      state.sse50.importMessage = "文件超过 2 MiB 上限，未读取。";
      state.sse50.previewError = state.sse50.importMessage;
      updateSse50ImportUi();
      return;
    }
    try {
      const text = await file.text();
      if (fileSeq !== state.sse50.fileSeq || state.sse50.importBusy || state.sse50.importing) return;
      state.sse50.importText = text;
      state.sse50.importName = file.name;
      state.sse50.importMessage = "已选择 " + file.name + "；请先点击「预览校验」执行 dry-run（不写库）。";
    } catch (e) {
      if (fileSeq !== state.sse50.fileSeq) return;
      state.sse50.importText = "";
      state.sse50.importName = "";
      state.sse50.previewError = "读取本地 CSV 失败：" + String(e);
    }
    updateSse50ImportUi();
  });
  $("#sse50-preview-btn")?.addEventListener("click", async () => {
    if (state.sse50.importBusy || state.sse50.importing) return;
    if (blockedByDesktopOnly("preview_sse50_financials_csv")) return;
    const submittedText = state.sse50.importText;
    if (!submittedText) {
      state.sse50.importMessage = "请先选择本地 CSV 文件。";
      updateSse50ImportUi();
      return;
    }
    const previewSeq = (state.sse50.previewSeq = (state.sse50.previewSeq || 0) + 1);
    state.sse50.importBusy = true;
    state.sse50.preview = null;
    state.sse50.previewText = "";
    state.sse50.importMessage = "正在本地 dry-run 校验 CSV（不写库）…";
    updateSse50ImportUi();
    try {
      const pv = await inv("preview_sse50_financials_csv", { text: submittedText });
      if (previewSeq !== state.sse50.previewSeq || state.sse50.importText !== submittedText) return;
      state.sse50.preview = pv;
      state.sse50.previewText = pv && pv.can_import ? submittedText : "";
      state.sse50.previewError = "";
      state.sse50.importMessage = pv.can_import ? "dry-run 完成：全部行通过；尚未写入，请核对预览后点击「确认导入」。" : "dry-run 完成：存在逐行错误，整批不可导入；未写库。";
    } catch (e) {
      if (previewSeq !== state.sse50.previewSeq) return;
      state.sse50.preview = null;
      state.sse50.previewText = "";
      state.sse50.previewError = String(e);
      state.sse50.importMessage = "dry-run 失败：未写库。";
    } finally {
      if (previewSeq === state.sse50.previewSeq) state.sse50.importBusy = false;
      updateSse50ImportUi();
    }
  });
  $("#sse50-import-btn")?.addEventListener("click", async () => {
    if (state.sse50.importBusy || state.sse50.importing) return;
    if (blockedByDesktopOnly("import_sse50_financials_csv")) return;
    const verifiedText = state.sse50.previewText;
    if (!state.sse50.preview || !state.sse50.preview.can_import || !verifiedText || verifiedText !== state.sse50.importText) {
      state.sse50.importMessage = "请先完成无错误的 dry-run 预览，再确认导入；本次未写入。";
      updateSse50ImportUi();
      return;
    }
    state.sse50.importing = true;
    state.sse50.importMessage = "正在事务导入 schema v3（保留版本/PIT）…";
    updateSse50ImportUi();
    try {
      const commit = await inv("import_sse50_financials_csv", { text: verifiedText });
      state.sse50.importMessage = commit && commit.message ? commit.message : "已导入 schema v3；请刷新证据卡。";
      state.sse50.preview = null;
      state.sse50.previewText = "";
      state.sse50.previewError = "";
      const selected = state.sse50.data && state.sse50.data.selected_code ? state.sse50.data.selected_code : undefined;
      await loadSse50Research(selected);
    } catch (e) {
      state.sse50.importMessage = "导入失败：" + String(e) + "；事务已回滚，未保留部分写入。";
      state.sse50.previewError = state.sse50.importMessage;
    } finally {
      state.sse50.importing = false;
      updateSse50ImportUi();
    }
  });
  updateSse50ImportUi();
}

async function loadSse50Research(code) {
  const seq = ++state.sse50.seq;
  state.sse50.loading = true;
  updateSse50ReadOnly();
  try {
    const data = await inv("get_sse50_research", code ? { code } : {});
    if (seq !== state.sse50.seq) return;
    if (currentPage !== "research" || state.researchMode !== "sse50") return;
    state.sse50.data = data;
    state.sse50.error = null;
    state.sse50.loaded = true;
    updateSse50ReadOnly();
  } catch (e) {
    if (seq !== state.sse50.seq) return;
    state.sse50.error = String(e);
    updateSse50ReadOnly();
  } finally {
    if (seq === state.sse50.seq) {
      state.sse50.loading = false;
      updateSse50ReadOnly();
    }
  }
}

function updateSse50ReadOnly() {
  if (currentPage !== "research" || state.researchMode !== "sse50") return;
  updateSse50PickerUi();
  const el = $("#sse50-research-readonly");
  if (!el) return;
  writeReadOnlyHtml(el, sse50EvidenceHtml());
}

/** 1.7.0：海外观察只读子页签（标普500 / 纳指100 / 美债官方曲线 / USD-CNY / QDII 同日折溢价）。
 *  独立于 A 股罗盘；异步加载只写只读槽位，不触碰任何页面表单。 */
function overseasEvidenceHtml() {
  const o = state.overseas;
  if (!o.data) {
    if (o.error) {
      return `<div class="rs-card" role="alert"><strong>海外观察读取失败：</strong>${esc(o.error)}。页面不会代填估值或默认数字。</div>`;
    }
    return `<div class="rs-card" role="status"><span class="spinner on" aria-hidden="true"></span> 正在读取海外观察证据（U.S. Treasury / CFETS / SPX / NDX100 / QDII）…</div>`;
  }
  const v = RM.overseasResearchView(o.data);
  const fmtNum = (val, digits = 2, suffix = "") =>
    val == null || !Number.isFinite(val) ? "缺失" : `${val.toFixed(digits)}${suffix}`;
  const fmtSigned = (val, digits = 2, suffix = "") =>
    val == null || !Number.isFinite(val) ? "缺失" : `${val >= 0 ? "+" : ""}${val.toFixed(digits)}${suffix}`;
  const notice = v.demo
    ? '<div class="notice" role="status"><strong>网页演示快照：</strong>当前不联网，以下为演示数据；官方指数估值仍按规约保持缺失（OVERSEAS_INDEX_VALUATION_UNLICENSED）。</div>'
    : (o.error ? `<div class="notice" role="status">刷新失败，保留上次证据：${esc(o.error)}</div>` : "");
  const t = v.treasury;
  const fx = v.fx;
  const cal = v.usCalendar || {};
  const calLine = cal.etDate
    ? `美东时钟（NYSE Rule 7.2）：<strong>${esc(cal.etDate)} ${esc(cal.etTime)} ${esc(cal.etOffset)}</strong> · ${esc(cal.sessionLabel)} · 目标美东交易日 <strong>${esc(cal.targetTradeDate || "—")}</strong>${cal.earlyCloseName ? ` · 提前收盘：${esc(cal.earlyCloseName)}` : ""}`
    : `美东时区 ${esc(v.usTimezone)} / 北京时区 ${esc(v.cnTimezone)}`;
  const idxRows = v.indices.map((idx) => {
    const posLabel = idx.ma200Position === "above" ? "站上 MA200" : idx.ma200Position === "below" ? "低于 MA200" : "样本不足";
    return `<tr>
      <td><strong>${esc(idx.name)}</strong><div class="page-sub">${esc(idx.code)} · ${esc(idx.secid)}</div></td>
      <td>${hs300StatusMark(idx.status)}<div class="page-sub">${esc(idx.tradeDate || "缺失")} (${esc(idx.timezone)})</div></td>
      <td class="num">${fmtNum(idx.close, 2)}</td>
      <td class="num">${fmtSigned(idx.change1dPct, 2, "%")}</td>
      <td class="num">${fmtSigned(idx.return20dPct, 2, "%")}</td>
      <td>${fmtNum(idx.ma200, 2)}<div class="page-sub">${esc(posLabel)}（样本 ${idx.samples}）</div></td>
      <td>${hs300StatusMark(idx.valuationStatus)}<div class="page-sub"><code>${esc(idx.valuationReason)}</code></div></td>
    </tr>`;
  }).join("");
  const qdiiRows = v.qdiiEtfs.map((e) => {
    const premReason = e.premiumReason ? ` · <code>${esc(e.premiumReason)}</code>` : "";
    const premDate = e.premiumAsOf ? `共同日 ${esc(e.premiumAsOf)}` : "无共同日";
    return `<tr>
      <td><strong>${esc(e.fundCode)}</strong> ${esc(e.fundName)}<div class="page-sub">跟踪 ${esc(e.tracksName)} (${esc(e.tracksIndex)}) · 币种 ${esc(e.currency)}</div></td>
      <td class="num">${fmtNum(e.close, 3)}<div class="page-sub">${esc(e.closeDate || "缺失")}</div></td>
      <td class="num">${fmtNum(e.unitNav, 4)}<div class="page-sub">${esc(e.navDate || "缺失")}</div></td>
      <td>${hs300StatusMark(e.premiumStatus)} <strong>${fmtSigned(e.premiumPct, 2, "%")}</strong><div class="page-sub">${premDate}${premReason}</div></td>
      <td class="num">${e.avgAmount20dYi == null ? "缺失" : `${e.avgAmount20dYi.toFixed(2)} 亿`}</td>
    </tr>`;
  }).join("");
  return `
    ${notice}
    <div class="rs-card" data-overseas-overlap role="note">
      <strong>重叠与独立域提示：</strong>${esc(v.overlapWarning || "标普500 与纳斯达克100 成分高度重叠，不合并评分。")}
      <div class="page-sub" style="margin-top:4px">${calLine}</div>
      <div class="page-sub" style="margin-top:2px">Schema ${esc(v.schema)} · 生成 ${esc(v.generatedAt || "—")} · 美东时区 ${esc(v.usTimezone)} / 北京时区 ${esc(v.cnTimezone)}</div>
    </div>
    <div class="rs-card" data-overseas-macro>
      <h3>宏观锚：美债官方曲线与 USD/CNY 汇率</h3>
      <div class="check-grid" style="display:grid;grid-template-columns:repeat(auto-fit,minmax(260px,1fr));gap:10px;margin-top:8px">
        <div class="hs300-row">
          <div><strong>U.S. Treasury 官方收益率曲线</strong> ${hs300StatusMark(t.status)}</div>
          <div class="hs300-meta">10Y 名义：<strong>${fmtNum(t.y10Pct, 2, "%")}</strong> · 2Y 名义：<strong>${fmtNum(t.y2Pct, 2, "%")}</strong> · 2s10s：<strong>${fmtSigned(t.spread2s10sPp, 2, " pp")}</strong></div>
          <div class="hs300-meta">10Y TIPS 实际利率：<strong>${fmtNum(t.tips10Pct, 2, "%")}</strong>${t.tipsAsOf ? `（${esc(t.tipsAsOf)}）` : ""} · 隐含盈亏平衡通胀：<strong>${fmtNum(t.breakeven10Pct, 2, "%")}</strong></div>
          <div class="page-sub">曲线日 ${esc(t.asOf || "缺失")} (${esc(t.timezone)}) · 来源 ${esc(t.source || "—")}${t.reason ? ` · ${esc(t.reason)}` : ""}</div>
          ${t.licenseNote ? `<div class="page-sub">${esc(t.licenseNote)}</div>` : ""}
        </div>
        <div class="hs300-row">
          <div><strong>汇率锚（${esc(fx.pair)}）</strong> ${hs300StatusMark(fx.status)}</div>
          <div class="hs300-meta">汇率：<strong>${fmtNum(fx.rate, 4)}</strong> · 口径：<strong>${esc(fx.kindLabel)}</strong></div>
          <div class="page-sub">日期 ${esc(fx.asOf || "缺失")}${fx.publishedAt ? ` · 发布 ${esc(fx.publishedAt)}` : ""} (${esc(fx.timezone)}) · 来源 ${esc(fx.source || "—")}${fx.reason ? ` · ${esc(fx.reason)}` : ""}</div>
          <div class="page-sub">人民币计价 QDII 同时承担美元指数波动与 USD/CNY 汇率波动，不得忽略汇率风险。</div>
        </div>
      </div>
    </div>
    <div class="rs-card" data-overseas-indices>
      <h3>海外核心指数（价格与 MA200 趋势观察；官方估值未获许可前恒为缺失）</h3>
      ${idxRows ? `<div class="table-scroll"><table><thead><tr><th>指数</th><th>状态与交易日</th><th class="num">收盘点位</th><th class="num">1日变动</th><th class="num">20日变动</th><th>MA200 位置</th><th>官方估值</th></tr></thead><tbody>${idxRows}</tbody></table></div>` : '<p class="page-sub">暂无海外指数数据（missing）。</p>'}
    </div>
    <div class="rs-card" data-overseas-qdii>
      <h3>国内可投 QDII ETF（同日同币种 CNY 折溢价核验）</h3>
      <p class="page-sub">严格按「同日人民币收盘价 ÷ 同日人民币单位净值 − 1」计算；QDII 净值常见 T+1/T+2 滞后，滞后时如实标注 <code>stale / NAV_LAGS_CLOSE</code>，绝不跨日错配。</p>
      ${qdiiRows ? `<div class="table-scroll"><table><thead><tr><th>QDII ETF</th><th class="num">收盘价 (CNY)</th><th class="num">单位净值 (CNY)</th><th>同日折溢价</th><th class="num">20日均成交额</th></tr></thead><tbody>${qdiiRows}</tbody></table></div>` : '<p class="page-sub">暂无 QDII ETF 数据（missing）。</p>'}
    </div>
    <div class="rs-card" data-overseas-gaps>
      <h3>数据缺口与口径声明</h3>
      <ul>${v.gaps.length ? v.gaps.map((g) => `<li><code>${esc(g)}</code></li>`).join("") : "<li>无显式缺口</li>"}</ul>
      <ul class="page-sub">${v.notes.map((n) => `<li>${esc(n)}</li>`).join("")}</ul>
    </div>`;
}

function updateOverseasReadOnly() {
  if (currentPage !== "research" || state.researchMode !== "overseas") return;
  const el = $("#overseas-research-readonly");
  if (!el) return;
  writeReadOnlyHtml(el, overseasEvidenceHtml());
  const btn = $("#overseas-reload");
  if (btn) setBusyButton(btn, state.overseas.loading);
}

function wireOverseasResearch() {
  $("#overseas-reload")?.addEventListener("click", () => {
    if (state.overseas.loading) return;
    loadOverseasResearch();
  });
}

async function loadOverseasResearch() {
  const seq = ++state.overseas.seq;
  state.overseas.loading = true;
  updateOverseasReadOnly();
  try {
    const data = await inv("get_overseas_research", {});
    if (seq !== state.overseas.seq) return;
    if (currentPage !== "research" || state.researchMode !== "overseas") return;
    state.overseas.data = data;
    state.overseas.error = null;
    state.overseas.loaded = true;
    updateOverseasReadOnly();
  } catch (e) {
    if (seq !== state.overseas.seq) return;
    state.overseas.error = String(e);
    updateOverseasReadOnly();
  } finally {
    if (seq === state.overseas.seq) {
      state.overseas.loading = false;
      updateOverseasReadOnly();
    }
  }
}

function refreshResearchReadOnly() {
  if (currentPage !== "research") return false;
  if (state.researchMode === "reports") return false;
  const pane = $("#tab-research");
  if (!pane) return false;
  if (state.researchMode === "hs300") return true; // 只读页签由显式加载/手动同步更新，后台行情/持仓刷新不触碰它
  if (state.researchMode === "sse50") return true; // 上证50只读槽位与 CSV 表单分离：后台刷新不重绘页签，也不触碰表单
  if (state.researchMode === "overseas") return true; // 海外观察只读槽位独立于 A 股行情刷新，由显式加载/刷新更新
  if (!state.market) {
    // 无行情时页面只有状态/加载骨架（没有研报工作台或纪律表单）；显式反映状态。
    renderResearch();
    return true;
  }
  const tab = RESEARCH_TABS.some(([k]) => k === state.researchTab) ? state.researchTab : "valuation";
  if (!pane.querySelector || !pane.querySelector("#research-summary-slot")) {
    // 从加载/错误骨架过渡到行情研判页：此前没有可编辑表单。
    renderResearch();
    return true;
  }
  const model = RM.researchModel(state.market);
  writeReadOnlyHtml($("#research-status-slot"), pageStatusHtml(marketStatusModel()));
  if (tab === "checklist") {
    // 只写只读摘要与证据；纪律表单容器的身份、按钮忙态、焦点保持不动。
    if (writeReadOnlyHtml($("#research-summary-slot"), researchSummaryInnerHtml(model, state.market.risks || []))) {
      wireResearchSummaryAction();
    }
    writeReadOnlyHtml($("#discipline-evidence"), rsChecklistEvidenceHtml(model));
    return true;
  }
  // 其余研判页签只重绘只读摘要/证据槽位；页签按钮与页面骨架不重建。
  if (writeReadOnlyHtml($("#research-summary-slot"), researchSummaryInnerHtml(model, state.market.risks || []))) {
    wireResearchSummaryAction();
  }
  const sectionEl = $("#research-section-readonly");
  if (sectionEl) {
    if (writeReadOnlyHtml(sectionEl, researchSectionHtml(model, tab), () => {
      if (tab === "sentiment" && state.idxChart) {
        try { state.idxChart.dispose(); } catch (e) {}
        state.idxChart = null;
      }
    })) {
      wireResearchSectionBody(pane, tab);
    }
  }
  return true;
}

function renderResearch() {
  const pane = $("#tab-research");
  if (!pane) return;
  if (state.idxChart) { try { state.idxChart.dispose(); } catch (e) {} state.idxChart = null; }
  const mode = state.researchMode;
  const frame = (body) => `
    ${pageHead("研判")}
    <div class="research-mode" role="tablist" aria-label="研判工作区">
      ${RESEARCH_VIEWS.map(([key, label]) => `<button type="button" id="rmode-${key}" data-rmode="${key}"
        role="tab" aria-controls="research-mode-body" aria-selected="${mode === key}" tabindex="${mode === key ? 0 : -1}">${label}</button>`).join("")}
    </div>
    <section id="research-mode-body" role="tabpanel" aria-labelledby="rmode-${mode}">${body}</section>`;
  const wireMode = () => wireTabStrip(pane, "[data-rmode]", (button) => {
    if (state.researchMode === button.dataset.rmode) return;
    state.researchMode = button.dataset.rmode;
    renderResearch();
  });
  if (mode === "reports") {
    pane.innerHTML = frame(researchWorkbenchHtml());
    wireMode();
    wireResearchWorkbench();
    return;
  }
  if (mode === "hs300") {
    pane.innerHTML = frame(`
      <div class="rs-card" id="hs300-controls" data-render-form>
        <div class="page-sub">沪深300研究只读证据（本地 SQLite；不联网；缺失/未覆盖显式显示，不构成评分、买卖指令或收益承诺）。</div>
        <div class="setting-actions" style="margin-top:8px">
          <button type="button" class="btn btn-ghost btn-sm" id="hs300-sync"${busyAttrs(state.hs300.syncing)}>手动同步研究数据（CSIndex / SSE / 广度）</button>
          <span class="settings-status" id="hs300-sync-status" role="status" aria-live="polite" aria-atomic="true">${esc(state.hs300.syncMsg || "")}</span>
        </div>
        <div class="page-sub" style="margin-top:6px">公告仅支持显式 CLI opt-in 元数据查询，不抓 PDF；08:45 晨间计划任务默认不创建；保留既有单一 16:10 Shisui Daily Report 任务。</div>
      </div>
      <section id="hs300-research-readonly" data-render-readonly aria-label="沪深300研究只读证据">${hs300EvidenceHtml()}</section>
      <div class="sample-note">证据口径：沪深300 PIT 成分等权 % above MA200（东财前复权 fqt=1、≥200 个有效收盘样本）；ETF 份额仅 SSE 官方已确认源，深市暂 missing；estimated_net_flow_cny 为「份额变动估算，非官方净流入」，缺净值/非相邻交易日/拆分标记时为空；财报按 schema v3 保留版本并按 knowledge_cutoff 查询，v3 前历史仅部分覆盖；仅本地证据，不接入统一评分/不做交易指令。</div>`);
    wireMode();
    wireHs300Research();
    loadHs300Research();
    return;
  }
  if (mode === "sse50") {
    pane.innerHTML = frame('<div id="sse50-picker-slot">' + sse50PickerHtml() + '</div><section id="sse50-research-readonly" data-render-readonly aria-label="上证50研究只读证据">' + sse50EvidenceHtml() + '</section>' + sse50ImportFormHtml());
    wireMode();
    wireSse50Research();
    updateSse50ReadOnly();
    loadSse50Research();
    return;
  }
  if (mode === "overseas") {
    pane.innerHTML = frame(`
      <div class="rs-card" id="overseas-controls" data-render-form>
        <div class="page-sub">海外观察独立只读域（标普500 / 纳指100 / U.S. Treasury 官方收益率曲线 / CFETS USD-CNY / QDII 同日 CNY 折溢价；独立于 A 股罗盘，不构成交易指令或收益承诺）。</div>
        <div class="setting-actions" style="margin-top:8px">
          <button type="button" class="btn btn-ghost btn-sm" id="overseas-reload"${busyAttrs(state.overseas.loading)}>刷新海外观察</button>
        </div>
      </div>
      <section id="overseas-research-readonly" data-render-readonly aria-label="海外观察只读证据">${overseasEvidenceHtml()}</section>
      <div class="sample-note">口径边界：美债仅采用 U.S. Treasury 官方公开 CSV（10Y/2Y/10Y TIPS）；汇率首选 CFETS 官方中间价；标普500 与纳指100 官方估值未获许可前恒为 missing（OVERSEAS_INDEX_VALUATION_UNLICENSED）；QDII 折溢价仅在同日同币种（CNY）下计算，滞后标 stale；不构成投资建议。</div>`);
    wireMode();
    wireOverseasResearch();
    loadOverseasResearch();
    return;
  }
  if (!state.market) {
    // 失败/加载统一走页面状态；工作区页签仍保留，研报工作台可继续使用。
    const status = pageStatusHtml(marketStatusModel());
    const fallback = status ? "" : '<div class="rs-card" role="status"><span class="spinner on" aria-hidden="true"></span> 行情数据加载中…</div>';
    pane.innerHTML = frame(`${status}${fallback}`);
    wireMode();
    return;
  }
  const model = RM.researchModel(state.market);
  const risks = state.market.risks || [];
  const tab = RESEARCH_TABS.some(([k]) => k === state.researchTab) ? state.researchTab : "valuation";
  state.researchTab = tab;

  try {
   pane.innerHTML = frame(`
    <div id="research-status-slot" data-render-readonly>${pageStatusHtml(marketStatusModel())}</div>

    <section class="research-summary rs-card" id="research-summary-slot" data-render-readonly aria-label="研判摘要">
      ${researchSummaryInnerHtml(model, risks)}
    </section>

    <div class="research-tabs-wrap">
      <div class="research-tabs" role="tablist" aria-label="研判分区" aria-orientation="horizontal">
        ${RESEARCH_TABS.map(([k, label]) => `<button type="button" role="tab" id="rtab-${k}" data-rtab="${k}" aria-controls="rs-body" aria-selected="${k === tab}" tabindex="${k === tab ? 0 : -1}" class="${k === tab ? "active" : ""}">${label}</button>`).join("")}
      </div>
    </div>
    <div id="rs-body" role="tabpanel" aria-labelledby="rtab-${tab}" tabindex="0">${tab === "checklist" ? researchSectionHtml(model, tab) : `<div id="research-section-readonly" data-render-readonly>${researchSectionHtml(model, tab)}</div>`}</div>
    ${aiReviewCardHtml()}
    <div class="sample-note">数据：${esc(state.market.source_note)} · 规则 ${esc(model.ruleVersion || "未运行")} · PE 分位来自中证指数官网序列（近 10 个自然年窗口、样本 ≥500，并列按 0.5 计）· 股息率来自中证指数估值文件（总股本口径，仅近 20 交易日）· 股债差取同标的同日交集 · 两融来自东财 · 汇金/社保/外资动向需人工跟踪。按《李大霄投资战略（第三版）》与巴菲特股东信的方法论整理证据，框架推演不代表作者本人观点。分析仅供参考，不构成投资建议。 <button type="button" class="link-btn" id="btn-research-glossary">查看术语表</button></div>`);
  } catch (err) {
    // A6：正文只给可行动的短句；堆栈默认折叠，先做诊断脱敏再展示与复制。
    const detail = redactDiagnosticText(String(err && err.stack || err));
    pane.innerHTML = `<div class="page-head"><div class="page-title-row"><h1>研判</h1>${demoBadgeHtml()}</div><div class="sub" style="color:var(--red)">研判页暂时无法正常显示，请刷新或稍后重试。</div></div>
      <details class="rs-card research-error">
        <summary>查看技术细节</summary>
        <pre class="err-detail">${esc(detail)}</pre>
        <div class="setting-actions"><button class="btn btn-ghost btn-sm" id="btn-research-err-copy">复制技术细节</button><span class="settings-status" id="research-err-copy-status" role="status" aria-live="polite" aria-atomic="true"></span></div>
      </details>`;
    $("#btn-research-err-copy")?.addEventListener("click", async () => {
      const st = $("#research-err-copy-status");
      try {
        await navigator.clipboard.writeText(detail);
        if (st) { st.textContent = "已复制。"; st.className = "settings-status ok"; }
      } catch (e) {
        if (st) { st.textContent = "剪贴板不可用，请手动选择上方文本。"; st.className = "settings-status"; }
      }
    });
    if (window.console) console.error(err);
    return;
  }

  wireMode();
  $("#btn-research-glossary")?.addEventListener("click", () => openGlossary());
  if (tab === "checklist") loadDiscipline();
  wireTabStrip(pane, "[data-rtab]", (button) => {
    if (state.researchTab === button.dataset.rtab) return;
    state.researchTab = button.dataset.rtab;
    renderResearch();
  });
  wireResearchSummaryAction();
  wireAiReviewCard();
  wireResearchSectionBody(pane, tab);
}

function condHtml(o) {
  // 市场观察行：状态徽标 + 事实 + 数值 + 截至/原因码；不再做 ok/no 判定。
  const cls = o.status === "available" ? "ok" : o.status === "stale" ? "no" : "na";
  const ico = o.status === "available" ? icon("check") : o.status === "stale" ? icon("alert") : "?";
  const value = o.value || "—";
  const asOf = o.as_of ? ` · 截至 ${esc(o.as_of)}` : "";
  return `<div class="check-item ${cls}" title="原因码 ${esc(o.reason)}">
    <span class="ck-ico">${ico}</span>
    <span class="ck-t">${esc(o.label)}</span>
    <span class="ck-d">${esc(value)}${asOf} · ${RM.statusLabel(o.status)} · ${esc(o.reason)}</span>
  </div>`;
}

function researchSectionHtml(model, tab) {
  if (tab === "valuation") return rsValuation(model);
  if (tab === "sentiment") return rsSentiment(model);
  if (tab === "structure") return rsStructure(model);
  if (tab === "leverage") return rsLeverage(model);
  if (tab === "history") return rsHistory();
  return rsChecklist(model);
}

/** PE 证据行：可用=色条+分档；过期/样本不足/缺失=状态与原因码，不出分档。 */
function peEvidenceRowRs(p) {
  return renderPeEvidenceRow(p, { isResearch: true });
}

function rsValuation(model) {
  const peRows = (model.peRows || []).map(peEvidenceRowRs).join("");
  const review = model.review;
  const pointAsOfLine = (model.valuations || [])
    .map((v) => `${esc(v.name)} ${esc(v.as_of || "—")}`)
    .join(" · ");

  const spreadRows = review
    ? [
        ["dividend", review.dividend_spread],
        ["earnings", review.earnings_spread],
      ].map(([k, s]) => {
        if (!s) return "";
        const val = finiteNumber(s.value);
        const pct = finiteNumber(s.pct);
        const histVal = finiteNumber(s.history_value);
        const value = val === null
          ? "—（数据缺失）"
          : `${val >= 0 ? "+" : ""}${val.toFixed(2)} 个百分点`;
        const pctPart = pct !== null
          ? ` · 历史分位 ${(pct * 100).toFixed(0)}%`
          : "";
        const stalePart = s.status === "stale" ? " · 数据过期" : "";
        const historyPart = histVal !== null
          ? ` · 历史参考 ${histVal >= 0 ? "+" : ""}${histVal.toFixed(2)} 个百分点（${esc(s.history_as_of || "—")}）`
          : "";
        return `<div class="rs-kv"><span class="k">${esc(RM.spreadSentence(k, s).split("（")[0])}</span>
          <span class="v">${value}${pctPart}${stalePart}${historyPart} · 截至 ${esc(s.as_of || "—")}</span></div>
          <div class="rs-note">${esc(s.detail)}（原因码 ${esc(s.reason)}）</div>`;
      }).join("")
    : `<div class="ov-empty">价值研判模块未运行，价差不可用。</div>`;

  const spot = model.div;
  const spotDy = finiteNumber(spot?.dy);
  const bond = finiteNumber(model.bond10);
  return `<div class="rs-section">
    <div class="rs-grid">
      <section class="rs-card">
        <div class="rs-card-head"><span class="rs-card-title">PE 分位（每指数各算各的）</span><span class="rs-card-sub">近 5 个自然年 · 样本 ≥500</span></div>
        ${(model.peRows || []).length ? `<div class="rs-pe-row rs-pe-head" aria-hidden="true"><span>指数</span><span>PE</span><span>历史分位</span><span>分位与分档</span></div>${peRows}` : `<div class="ov-empty">PE 证据不可用。</div>`}
        <div class="rs-note">口径：同指数、同口径的有限正 PE；只用评估日前可得历史；并列按「低于 + 0.5×等于」计。≤30% 历史低位、≥70% 历史高位，中间历史中段；样本不足或过期时不出分档。</div>
        <div class="rs-note">PE 截至：${(model.peRows || []).map((p) => `${esc(p.name)} ${esc(p.as_of || "—")}`).join(" · ") || "—"}</div>
      </section>
      <section class="rs-card">
        <div class="rs-card-head"><span class="rs-card-title">股债差（同日）</span><span class="rs-card-sub">两种口径 · 最近共同日期</span></div>
        ${spreadRows}
        <div class="rs-kv"><span class="k">沪深300 股息率</span><span class="v">${spot && spotDy !== null ? `${spotDy.toFixed(2)}% · 截至 ${esc(spot.date || "—")}` : "—"}</span></div>
        <div class="rs-kv"><span class="k">10 年期国债</span><span class="v">${bond !== null ? `${bond.toFixed(2)}% · 截至 ${esc(model.bondAsOf || "—")}` : "—"}</span></div>
        <div class="rs-note">价差只在两列序列存在同一有效日期时生成，并标注该日期；不冒充当日。历史不足时只给数值，不给分位。</div>
      </section>
    </div>
    <section class="rs-card">
      <div class="rs-card-head"><span class="rs-card-title">宽基点位分位</span><span class="rs-card-sub">仅价格背景，不作估值证据</span></div>
      ${(model.valuations || []).map((v) => `<div class="rs-kv"><span class="k">${esc(v.name)}</span><span class="v">${esc(RM.fmtPctOrNull(v.pct))}</span></div>`).join("")}
      <div class="rs-note">点位截至：${pointAsOfLine || "—"}</div>
      <div class="rs-note">点位的 10 年分位受历史区间影响很大；本书坚持用 PE / 股息率等估值指标，而不是点位预测。</div>
        ${dataSourcesHtml(model.m)}
</section>
  </div>`;
}

function rsSentiment(model) {
  const m = model.m;
  const sentimentObs = (model.marketObs || []).filter((o) => o.key.startsWith("sentiment:"));
  // 周期切换只在有足够点位时才有意义；空/单点序列不保留可点击的无操作控件。
  const idxPoints = Array.isArray(m.idx_points) ? m.idx_points : [];
  const idxNorm = normalizeChartSeries(idxPoints.map((p) => p?.date), idxPoints.map((p) => p?.close));
  const hasIdxSeries = idxNorm.validCount >= 2;
  const idxLastDate = idxPoints.length ? (idxPoints[idxPoints.length - 1]?.date || "") : "";
  // H3：温度缺失或关键输入过期都不画环、不出 0 值；原因码直接来自后端。
  const ev = RM.marketEvidence(m);
  const tempNum = finiteNumber(m.temperature);
  const tempUnavailable = ev.temperature.unavailable || tempNum === null;
  const volumeUnavailable = ev.volume.unavailable;
  const amountNum = finiteNumber(m.amount_yi);
  const amountUnavailable = ev.amount.unavailable || amountNum === null;
  const temperatureText = tempUnavailable
    ? `— · ${evidenceNoteText(ev.temperature.reason, "行情数据缺失")}`
    : `${tempNum.toFixed(1)} · ${m.band ?? ""}`;
  return `<div class="rs-section">
    <div class="rs-grid">
      <section class="rs-card rs-ring">
        ${tempUnavailable ? `<div class="rs-note">市场温度不可用：${esc(evidenceNoteText(ev.temperature.reason, "行情数据缺失"))}</div>` : ringSvg(tempNum, m.band)}
        <div class="ring-caption">温度越高，市场越热；反向指标</div>
      </section>
      <section class="rs-card">
        <div class="rs-card-head"><span class="rs-card-title">情绪与量能观察</span><span class="rs-card-sub">反向 · 与估值证据并列</span></div>
        <div class="check-list">${sentimentObs.map(condHtml).join("")}</div>
        <div class="rs-kv"><span class="k">两市成交额</span><span class="v">${amountUnavailable ? "—" : fmtAmount(amountNum)}</span></div>
        ${amountUnavailable ? `<div class="rs-note">两市成交额不可用：${esc(evidenceNoteText(ev.amount.reason, "amount_missing"))}</div>` : ""}
        <div class="rs-kv"><span class="k">市场温度</span><span class="v">${esc(temperatureText)}</span></div>
        ${volumeUnavailable ? `<div class="rs-note">量能 120 日分位：—（${esc(evidenceNoteText(ev.volume.reason, "量能不可用"))}）</div>` : ""}
        <div class="rs-note">温度与量能是反向指标：冰点不等于立刻反转，过热也不等于马上下跌；情绪与估值是两个维度，冲突时两条事实都保留。</div>
      </section>
    </div>
    <section class="rs-card">
      <div class="rs-card-head">
        <span class="rs-card-title">沪深300</span>
        <span class="rs-card-sub">趋势仅作辅助</span>
        <span class="spacer"></span>
        ${hasIdxSeries ? `<div class="mini-seg" id="idx-seg" role="group" aria-label="行情周期">
          ${[[62, "3月"], [124, "6月"], [245, "1年"]].map(([p, label]) => `<button type="button" data-p="${p}" class="${p === state.idxPeriod ? "active" : ""}" aria-pressed="${p === state.idxPeriod}">${label}</button>`).join("")}
        </div>` : ""}
      </div>
      <div class="chart-meta">
        <span>沪深300</span><span>日线 · 收盘点位（点）</span><span>未复权价格</span>
        <span>来源 ${esc(marketProvenanceText())}</span><span>截至 ${esc(idxLastDate || model.evalDate || "—")}</span>
      </div>
      ${!hasIdxSeries
        ? `<div class="rs-empty">指数日线序列不可用；请刷新行情或在「数据与缓存」查看来源。</div>`
        : `<div id="idx-chart" class="idx-chart-box"></div>`}
    </section>
  </div>`;
}

function rsStructure(model) {
  const m = model.m;
  // 第四组：涨跌条从中线起算——涨向右、跌向左；±3%（pct=0.03）为半轨满幅
  // （即 50% 轨宽），超出如实封顶在半轨。
  const rows = (m.indices || []).map((i) => {
    const price = finiteNumber(i.price);
    const pct = finiteNumber(i.pct);
    const w = pct === null ? 0 : Math.min(50, Math.abs(pct) / 0.03 * 50);
    return `<div class="struct-row">
      <span class="sr-name">${esc(i.name)}</span>
      <span class="sr-price num">${price === null ? "—" : price.toFixed(2)}</span>
      <span class="sr-bar"><i class="${pct === null ? "" : (pct >= 0 ? "up" : "down")}" style="width:${w.toFixed(1)}%"></i></span>
      <span class="sr-pct num ${pct === null ? "" : (pct >= 0 ? "pos" : "neg")}">${fmtPct(pct)}</span>
    </div>`;
  }).join("");
  const spreadObs = (model.marketObs || []).find((o) => o.key === "structure:spread20");
  const hs50 = (m.indices || []).find((i) => i.name === "上证50") || null;
  const cyb = (m.indices || []).find((i) => i.name === "创业板50") || null;
  return `<div class="rs-section">
    <section class="rs-card">
      <div class="rs-card-head"><span class="rs-card-title">当日结构</span><span class="rs-card-sub">同一时刻，不同资产的命运</span></div>
      ${rows}
      <div class="rs-note">上证50 ${hs50 ? fmtPct(hs50.pct) : "—"} · 创业板50 ${cyb ? fmtPct(cyb.pct) : "—"} · 近 20 日收益差 ${model.spread === null ? "数据不可用" : `${(model.spread * 100).toFixed(1)}pct`}。差值 >2% 视为核心资产占优，<-2% 视为高估品种占优。</div>
    </section>
    <section class="rs-card">
      <div class="rs-card-head"><span class="rs-card-title">结构观察</span><span class="rs-card-sub">书的判断</span></div>
      ${spreadObs ? `<div class="check-list">${condHtml(spreadObs)}</div>` : `<div class="ov-empty">结构分化观察不可用。</div>`}
      <p class="rs-card-sub" style="font-size:12.5px;line-height:1.8;color:var(--label-2)">“这只是好股票的牛市，差股票是熊市甚至出清市。”齐涨齐跌时代结束，答案不在指数点位，而在持有什么。结构分化越明显，越应回到估值与质量。</p>
      <div class="rs-note">结构数据只描述当下，不构成风格轮动建议。</div>
    </section>
  </div>`;
}

function rsLeverage(model) {
  const margin = model.margin;
  const etf = model.etfVol;
  // P0.2：margin 各数值字段可为 null；0 是有效事实，只有 null 显示「—」。
  const marginLabels = {
    rzye_yi: "融资余额",
    pct_float: "占流通市值",
    chg20: "20 日变化",
    net_buy_10d_yi: "近 10 日净买入",
  };
  const missingFields = margin && Array.isArray(margin.missing_fields) ? margin.missing_fields : [];
  const missingLabels = [...new Set(missingFields.map((field) => marginLabels[field]).filter(Boolean))];
  const missingNote = missingFields.length
    ? `<div class="rs-note">部分字段缺失${missingLabels.length ? `：${esc(missingLabels.join("、"))}` : ""}</div>`
    : "";
  const marginValue = (value, format) => Number.isFinite(value) ? format(value) : "—";
  const asOfText = margin
    ? (margin.as_of ? `数据截至 ${esc(margin.as_of)}` : "数据日期未知")
    : "东财日频";
  return `<div class="rs-section">
    <div class="rs-grid">
      <section class="rs-card">
        <div class="rs-card-head"><span class="rs-card-title">两融杠杆</span><span class="rs-card-sub">${asOfText}</span></div>
        ${margin ? `
          <div class="rs-kv"><span class="k">融资余额</span><span class="v">${marginValue(margin.rzye_yi, (value) => `${(value / 10000).toFixed(2)}万亿`)}</span></div>
          <div class="rs-kv"><span class="k">占流通市值</span><span class="v">${marginValue(margin.pct_float, (value) => `${value.toFixed(2)}%`)}</span></div>
          <div class="rs-kv"><span class="k">20 日变化</span><span class="v">${marginValue(margin.chg20, (value) => `${(value * 100).toFixed(1)}%`)}</span></div>
          <div class="rs-kv"><span class="k">近 10 日净买入</span><span class="v">${marginValue(margin.net_buy_10d_yi, (value) => `${value >= 0 ? "+" : ""}${value.toFixed(0)} 亿`)}</span></div>
          ${missingNote}
        ` : `<div class="ov-empty">两融数据不可用。</div>`}
        <div class="rs-note">杠杆是顶部预警变量之一；底部特征通常是杠杆出清。当前只展示水平，不代替书中“去杠杆/加杠杆”的政策判断。</div>
      </section>
      <section class="rs-card">
        <div class="rs-card-head"><span class="rs-card-title">风向标 · 代理</span><span class="rs-card-sub">部分可观察</span></div>
        <div class="rs-kv"><span class="k">宽基 ETF 活跃度</span><span class="v">${etf != null ? `${(etf * 100).toFixed(0)}%` : "—"}</span></div>
        <div class="rs-kv"><span class="k">口径</span><span class="v">510300 成交量 60 日分位</span></div>
        <div class="rs-note">汇金、社保、外资动向无公开实时数据；ETF 份额级数据不可得，这里用成交活跃度代理，只作观察，不伪造结论。</div>
      </section>
    </div>
  </div>`;
}

/** 观察清单页只读证据：后台刷新只允许更新这一块，纪律确认表单在其外。 */
function rsChecklistEvidenceHtml(model) {
  const obs = model.marketObs || [];
  const pe = model.peRows || [];
  const peRowsHtml = pe.map(peEvidenceRowRs).join("");
  return `
    <div class="rs-grid">
      <section class="rs-card">
        <div class="rs-card-head"><span class="rs-card-title">市场观察清单</span><span class="rs-card-sub">${esc(model.ruleVersion || "规则未运行")} · 评估日 ${esc(model.evalDate || "—")}</span></div>
        <div class="check-list">${obs.map(condHtml).join("")}</div>
        ${model.conflicts.length
          ? model.conflicts.map((c) => `<div class="rs-note" style="color:var(--orange)">${esc(c)}</div>`).join("")
          : `<div class="rs-note">当前没有估值与情绪并存的冲突记录。</div>`}
        <div class="rs-note">每条观察登记状态与原因码；估值未知、样本不足、数据过期都在此如实呈现，不冒充结论。</div>
      </section>
      <section class="rs-card">
        <div class="rs-card-head"><span class="rs-card-title">估值证据（重复列示）</span><span class="rs-card-sub">状态 / 原因码</span></div>
        ${pe.length ? `<div class="rs-pe-row rs-pe-head" aria-hidden="true"><span>指数</span><span>PE</span><span>历史分位</span><span>分位与分档</span></div>${peRowsHtml}` : `<div class="ov-empty">PE 证据不可用。</div>`}
        <div class="rs-note">完整口径见「估值证据」页签。</div>
      </section>
    </div>
    <section class="rs-card action-card">
      <div class="rs-card-head"><span class="rs-card-title">纪律清单</span><span class="rs-card-sub">书中框架 · 人工自查</span></div>
      <ol>
        <li>余钱投资：30-50 年不用，且能承受净值波动</li>
        <li>只买最低估、最优质、高股息的蓝筹龙头</li>
        <li>分批：在悲观中逆向布局，不追高</li>
        <li>不杠杆、不投机、少交易</li>
        <li>远离高估五类：小、新、差、题材、伪成长</li>
        <li>长期持有 ≠ 永不卖出：若价格明显高于有依据的估值区间，复核持有假设</li>
      </ol>
    </section>`;
}

function rsChecklist(model) {
  return `<div class="rs-section">
    <div id="discipline-evidence" data-render-readonly>${rsChecklistEvidenceHtml(model)}</div>
    <section class="rs-card" id="discipline-card" data-render-form>
      <div class="rs-card-head">
        <span class="rs-card-title">资金纪律确认</span>
        <span class="rs-card-sub">本地逐项确认 · 不读取银行账户或推断现金</span>
      </div>
      <div id="discipline-body"><div class="rs-note">读取确认状态…</div></div>
      <div class="rs-note">四项全部确认是「研究优先状态」的必要条件之一；短期涨跌变化不能单独切换该状态。确认保存在本机 app_prefs.json。</div>
    </section>
  </div>`;
}

/* ---------- 资金纪律确认（1.2.14） ---------- */
let disciplineSeq = 0;
let disciplineSaveSeq = 0;
let disciplineLastError = null;
let disciplineBusy = false;

/** 纪律确认表单从磁盘权威状态渲染；仅初始进入/保存完成后显式调用，后台只读刷新绝不调用。 */
async function loadDiscipline(opts = {}) {
  const body = $("#discipline-body");
  if (!body) return;
  const seq = ++disciplineSeq;
  let d = null;
  try {
    d = await inv("get_discipline");
  } catch (e) {
    if (body.isConnected && seq === disciplineSeq) {
      body.innerHTML = `<div class="rs-note err">读取确认状态失败：${esc(String(e))}</div>`;
    }
    return;
  }
  if (seq !== disciplineSeq || !body.isConnected) return;
  const items = [
    ["surplus_confirmed", "余钱", "30–50 年不用、能承受波动，两条同时满足"],
    ["no_leverage", "不杠杆", "融资融券/杠杆产品均不使用"],
    ["understandable", "能理解标的", "知道买的是什么、跟什么指数"],
    ["risk_budget", "风险预算", "已设定可承受回撤与仓位上限"],
  ];
  body.innerHTML = items.map(([k, label, desc]) => {
    const v = d[k];
    const cls = v === true ? "ok" : v === false ? "no" : "na";
    const text = v === true ? "已确认" : v === false ? "明确否" : "未确认";
    return `<div class="check-item with-action ${cls}">
      <span class="ck-ico">${v === true ? icon("check") : v === false ? icon("x") : "?"}</span>
      <span class="ck-t">${esc(label)}<span class="hold-meta"> · ${esc(desc)}</span></span>
      <span class="ck-d">${text}</span>
      <button class="btn btn-ghost btn-sm" style="white-space:nowrap" data-disc="${k}" data-v="${v === true ? "false" : "true"}" aria-label="切换${esc(label)}确认状态，当前${text}">
        ${v === true ? "撤销" : "确认"}
      </button>
    </div>`;
  }).join("");
  if (disciplineLastError) {
    body.insertAdjacentHTML("beforeend", `<div class="rs-note err">${esc(disciplineLastError.text)}</div>`);
  }
  body.querySelectorAll("[data-disc]").forEach((btn) => {
    btn.addEventListener("click", async () => {
      if (disciplineBusy) return;
      const key = btn.dataset.disc;
      const value = btn.dataset.v === "true";
      const saveSeq = ++disciplineSaveSeq;
      disciplineBusy = true;
      // T3：忙态只用 aria-disabled + 事件守卫，不设 disabled（避免焦点被浏览器丢给 body）。
      // 后台只读刷新不触碰本表单；成功重读后把焦点还原到同一确认键。
      body.querySelectorAll("[data-disc]").forEach((b) => setBusyButton(b, true));
      try {
        // B4：只送 field+value，后端按磁盘最新内容读改写——连续确认两项
        // 互不覆盖；失败时明确报错，页面状态不变。
        const saved = await inv("save_discipline", { field: key, value });
        // 后端是唯一事实源：任何一次保存成功后都从磁盘重读当前页面，
        // 这样 A 挂起、B 成功、A 最后提交时，视图最终显示 A+B。
        // 晚到失败不得覆盖新成功提示（下方 catch 用 saveSeq 守卫）。
        // 数据重读与错误提示分开：旧成功也重读持久化状态，但不清除较新的失败提示。
        if (saveSeq === disciplineSaveSeq) disciplineLastError = null;
        await loadDiscipline({ focusKey: key });
        // 全部确认且当前在持仓页 → 刷新组合审阅（研究优先状态可能变化）。
        const allOk = ["surplus_confirmed", "no_leverage", "understandable", "risk_budget"].every((k) => saved[k] === true);
        if (allOk && currentPage === "holdings") loadPortfolioReview();
      } catch (e) {
        if (saveSeq === disciplineSaveSeq) {
          const text = `保存失败：${String(e)}`;
          disciplineLastError = { seq: saveSeq, text };
          const live = $("#discipline-body");
          if (live) live.insertAdjacentHTML("beforeend", `<div class="rs-note err">${esc(text)}</div>`);
        }
      } finally {
        disciplineBusy = false;
        if (saveSeq === disciplineSaveSeq) {
          const liveBody = $("#discipline-body");
          if (liveBody) liveBody.querySelectorAll("[data-disc]").forEach((b) => setBusyButton(b, false));
        }
      }
    });
  });
  const focusKey = opts && opts.focusKey ? String(opts.focusKey) : "";
  if (focusKey) {
    Array.from(body.querySelectorAll("[data-disc]")).find((b) => b.dataset.disc === focusKey)?.focus?.({ preventScroll: true });
  }
}

function rsHistory() {
  const bottom = BACKTEST.map((r) => `
    <div class="bt-row">
      <span class="bt-t">${esc(r.label)}<span class="bt-d">${esc(r.date)}</span></span>
      <span class="num">${(r.pxPct * 100).toFixed(0)}%</span>
      <span class="num">${r.pePct === null ? "—" : (r.pePct * 100).toFixed(0) + "%"}</span>
      <span class="num">${(r.volPct * 100).toFixed(0)}%</span>
      <span class="num">${(r.dd * 100).toFixed(0)}%</span>
    </div>`).join("");
  const top = TOPS.map((r) => `
    <div class="bt-row">
      <span class="bt-t">${esc(r.label)}<span class="bt-d">${esc(r.date)}</span></span>
      <span class="num">${(r.pxPct * 100).toFixed(0)}%</span>
      <span class="num">${r.pePct === null ? "—" : (r.pePct * 100).toFixed(0) + "%"}</span>
      <span class="num">${(r.volPct * 100).toFixed(0)}%</span>
      <span class="num">${(r.ret60 * 100).toFixed(0)}%</span>
    </div>`).join("");
  return `<div class="rs-section">
    <section class="rs-card">
      <div class="rs-card-head"><span class="rs-card-title">历史大底对照</span><span class="rs-card-sub">点位分位 vs PE 分位</span></div>
      <div class="bt-row bt-head"><span>时点</span><span>点位分位</span><span>PE 分位</span><span>量能分位</span><span>回撤</span></div>
      ${bottom}
      <div class="bt-note">历史大底的点位分位在 ${(Math.min(...BACKTEST.map((r) => r.pxPct)) * 100).toFixed(0)}%–${(Math.max(...BACKTEST.map((r) => r.pxPct)) * 100).toFixed(0)}% 之间大幅漂移；可得的 PE 分位集中在 ${(Math.min(...BACKTEST.filter((r) => r.pePct !== null).map((r) => r.pePct)) * 100).toFixed(0)}%–${(Math.max(...BACKTEST.filter((r) => r.pePct !== null).map((r) => r.pePct)) * 100).toFixed(0)}%。这是本书以估值为锚、不以点位预测的原因。</div>
    </section>
    <section class="rs-card">
      <div class="rs-card-head"><span class="rs-card-title">历史顶部对照</span><span class="rs-card-sub">PE 分位 96%–99.8%</span></div>
      <div class="bt-row bt-head"><span>时点</span><span>点位分位</span><span>PE 分位</span><span>量能分位</span><span>60日涨幅</span></div>
      ${top}
      <div class="bt-note">顶部时 PE 分位高达 96%–99.8%、60 日涨幅 +5%~+56%；而底部 60 日涨幅全部为负。因此把“亢奋段（近 60 日涨幅>15%）”作为顶部辅助条件。</div>
    </section>
  </div>`;
}

/* ---------- 行情图（研判·情绪） ---------- */
function renderIndexChart() {
  const isStillActive = () =>
    currentPage === "research" &&
    state.researchMode === "market" &&
    state.researchTab === "sentiment" &&
    Boolean(state.market);
  if (!isStillActive() || !window.echarts) return;
  const div = document.getElementById("idx-chart");
  const pts = Array.isArray(state.market.idx_points) ? state.market.idx_points : [];
  if (!div || pts.length < 2) return;
  const norm = normalizeChartSeries(pts.map((p) => p?.date), pts.map((p) => p?.close));
  if (norm.validCount < 2) return;
  const maAll = computeMovingAverage(norm.closes, 60, 2);
  const n = Math.min(state.idxPeriod, norm.closes.length);
  const closes = norm.closes.slice(-n);
  const dates = norm.dates.slice(-n);
  const ma = maAll.slice(-n);
  if (closes.filter((v) => v !== null).length < 2) return;
  mountLineChart({
    div,
    refKey: "idxChart",
    isStillActive,
    dates,
    gridRight: 12,
    xLabelDivisor: 6,
    digits: 2,
    series: [
      {
        name: "沪深300", role: "primary", data: closes,
      },
      { name: "MA60", role: "ma60", data: ma },
    ],
  });
}

function ringSvg(value, band) {
  const v = Math.max(0, Math.min(100, value));
  const R = 100;
  const Cc = 2 * Math.PI * R;
  const dash = ((Cc * v) / 100).toFixed(1);
  const color = band === "过热" ? C.up : band === "冷却" ? C.teal : C.hold;
  return `<div class="ring-wrap">
    <svg viewBox="0 0 240 240" xmlns="http://www.w3.org/2000/svg">
      <circle cx="120" cy="120" r="${R}" fill="none" stroke="${C.ringTrack}" stroke-width="14"/>
      <circle cx="120" cy="120" r="${R}" fill="none" stroke="${color}" stroke-width="14"
        stroke-linecap="round" class="ring-arc"
        data-dash="${dash} ${Cc.toFixed(1)}"
        style="stroke-dasharray:${dash} ${Cc.toFixed(1)}"
        transform="rotate(-90 120 120)"/>
    </svg>
    <div class="ring-center">
      <div class="ring-val" style="color:${color}">${value.toFixed(1)}</div>
      <div class="ring-band" style="color:${color}">${esc(band)}</div>
    </div>
  </div>`;
}

/* ---------- 设置 ---------- */
function settingsPageHead(title, desc, meta = "") {
  return `<header class="settings-page-head">
    <div><h2>${title}</h2><p class="desc">${desc}</p></div>
    ${meta ? `<span class="settings-page-meta">${meta}</span>` : ""}
  </header>`;
}

function renderSettings(section) {
  const pane = $("#tab-settings");
  if (!pane) return;
  if (!SETTINGS_LABELS[section]) section = "appearance";
  state.settingsSection = section;
  const hasUpdate = Boolean(state.updateInfo && state.updateInfo.available);
  pane.innerHTML = `
    <div class="settings-surface">
      <nav class="settings-nav" aria-label="设置分区">
        <div class="settings-nav-head">
          <div class="settings-nav-title-row">
            <h1 class="settings-nav-title">设置</h1>
            ${IS_DEMO ? `<span class="page-badge">演示数据</span>` : ""}
          </div>
          <button type="button" class="settings-return" data-nav="overview" aria-label="返回工作台">${icon("chevron")}返回工作台</button>
        </div>
        ${LM.SETTINGS_NAV_GROUPS.map((group) => `<div class="settings-nav-group" data-settings-group="${esc(group.id)}">
          <div class="settings-nav-label">${esc(group.label)}</div>
          ${group.items.map((item) => `<button type="button" class="settings-nav-item${item.key === section ? " active" : ""}" data-settings="${esc(item.key)}" ${item.key === section ? 'aria-current="page"' : ""}>
            <span class="snav-title-row"><span class="snav-title">${esc(item.label)}</span>${item.key === "about" && hasUpdate ? `<span class="snav-badge">有更新</span>` : ""}</span>
            <span class="snav-desc">${esc(item.desc)}</span>
          </button>`).join("")}
        </div>`).join("")}
      </nav>
      <div class="settings-panel" id="settings-panel"></div>
    </div>`;
  pane.querySelectorAll("[data-settings]").forEach((btn) => {
    btn.addEventListener("click", () => selectSettingsSection(btn.dataset.settings));
  });
  renderSettingsPanel(section);
}

async function selectSettingsSection(section) {
  if (section === state.settingsSection) return;
  // 离开模型设置分区时，未保存的档案草稿先确认（取消则留守）。
  if (needsAiLeaveConfirm() && !(await confirmLeaveAiDirty())) return;

  state.settingsSection = section;
  document.querySelectorAll("[data-settings]").forEach((btn) => {
    const active = btn.dataset.settings === section;
    btn.classList.toggle("active", active);
    if (active) btn.setAttribute("aria-current", "page");
    else btn.removeAttribute("aria-current");
  });
  $("#crumb-page").textContent = `设置 · ${settingsLabel(section)}`;
  syncNavAria("settings", section);
  renderSettingsPanel(section);
}

function renderSettingsPanel(section) {
  const panel = $("#settings-panel");
  if (!panel) return;
  panel.scrollTop = 0;
  if (section === "appearance") return renderAppearancePanel(panel);
  if (section === "tray") return renderTrayPanel(panel);
  if (section === "keys") return renderKeysPanel(panel);
  if (section === "ai") return renderAiPackagePanel(panel);
  if (section === "advisor") return renderAdvisorSettingsPanel(panel);
  if (section === "data") return renderDataPanel(panel);
  return renderAboutPanel(panel);
}

function renderAppearancePanel(panel) {
  panel.innerHTML = `
    ${settingsPageHead("外观与显示", "深色适合看盘，浅色适合白天阅读；主题、界面密度与动效偏好仅保存在本机。", "偏好与行为")}
    <div class="settings-stack">
      <section class="settings-card settings-card-theme">
        <div class="settings-card-head">
          <div><h3>主题</h3><p class="desc">跟随系统会随系统深浅即时切换；左侧日期栏图标只快速切换深色/浅色。</p></div>
        </div>
        <div class="theme-choice theme-grid" role="group" aria-label="主题">
          <button data-theme-choice="dark" class="theme-option ${state.themeMode === "dark" ? "active" : ""}" aria-pressed="${state.themeMode === "dark"}">
            <span class="theme-preview preview-dark" aria-hidden="true"><i></i><i></i><i></i></span>
            <span class="theme-option-label">${icon("moon")}<b>深色</b></span>
            <span class="theme-option-state" aria-hidden="true">${icon("check")}</span>
          </button>
          <button data-theme-choice="light" class="theme-option ${state.themeMode === "light" ? "active" : ""}" aria-pressed="${state.themeMode === "light"}">
            <span class="theme-preview preview-light" aria-hidden="true"><i></i><i></i><i></i></span>
            <span class="theme-option-label">${icon("sun")}<b>浅色</b></span>
            <span class="theme-option-state" aria-hidden="true">${icon("check")}</span>
          </button>
          <button data-theme-choice="system" class="theme-option ${state.themeMode === "system" ? "active" : ""}" aria-pressed="${state.themeMode === "system"}">
            <span class="theme-preview preview-system" aria-hidden="true"><i></i><i></i><i></i></span>
            <span class="theme-option-label">${icon("monitor")}<b>跟随系统</b></span>
            <span class="theme-option-state" aria-hidden="true">${icon("check")}</span>
          </button>
        </div>
      </section>
      <div class="settings-grid">
        <section class="settings-card">
          <div class="settings-card-head"><div><h3>界面密度</h3><p class="desc">紧凑模式减少留白，适合小屏或信息密集时使用。</p></div></div>
          <div class="theme-choice segmented" role="group" aria-label="界面密度">
            <button data-density-choice="comfortable" class="${densityName === "comfortable" ? "active" : ""}" aria-pressed="${densityName === "comfortable"}">舒适</button>
            <button data-density-choice="compact" class="${densityName === "compact" ? "active" : ""}" aria-pressed="${densityName === "compact"}">紧凑</button>
          </div>
        </section>
        <section class="settings-card">
          <div class="settings-card-head"><div><h3>动效</h3><p class="desc">减少页面与图表动效（入场、悬停、图表动画）。</p></div></div>
          <div class="theme-choice segmented" role="group" aria-label="动效">
            <button data-motion-choice="full" class="${motionName === "full" ? "active" : ""}" aria-pressed="${motionName === "full"}">完整</button>
            <button data-motion-choice="reduced" class="${motionName === "reduced" ? "active" : ""}" aria-pressed="${motionName === "reduced"}">减少</button>
          </div>
        </section>
      </div>
      <aside class="settings-note">${icon("info")}<span>持仓、AI Key、研判报告与界面偏好都只保存在本机；AI 解读只向当前档案的接口发送市场快照与持仓信号摘要。</span></aside>
    </div>`;
  panel.querySelectorAll("[data-theme-choice]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const choice = btn.dataset.themeChoice;
      applyTheme(choice, false);
      renderSettingsPanel("appearance");
      panel.querySelector(`[data-theme-choice="${CSS.escape(choice)}"]`)?.focus?.();
    });
  });
  panel.querySelectorAll("[data-density-choice]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const choice = btn.dataset.densityChoice;
      densityName = choice;
      try { localStorage.setItem("cm-density", densityName); } catch (e) {}
      applyDisplayPrefs();
      renderSettingsPanel("appearance");
      panel.querySelector(`[data-density-choice="${CSS.escape(choice)}"]`)?.focus?.();
    });
  });
  panel.querySelectorAll("[data-motion-choice]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const choice = btn.dataset.motionChoice;
      motionName = choice;
      try { localStorage.setItem("cm-motion", motionName); } catch (e) {}
      applyDisplayPrefs();
      renderSettingsPanel("appearance");
      panel.querySelector(`[data-motion-choice="${CSS.escape(choice)}"]`)?.focus?.();
    });
  });
}

/* ---------- B1 启动与托盘 ---------- */
function renderTrayPanel(panel) {
  panel.innerHTML = `
    ${settingsPageHead("启动与托盘", "关闭与启动行为都保存在本机 app_prefs.json。", "偏好与行为")}
    <div class="settings-grid">
      <section class="settings-card">
        <div class="settings-card-head"><div><h3>关闭行为</h3><p class="desc">点 X 后退出程序或最小化到托盘；选择会被记住。</p></div></div>
        <div class="setting-actions">
          <button class="btn btn-ghost btn-sm" data-close-pref="ask" aria-pressed="false">每次询问</button>
          <button class="btn btn-ghost btn-sm" data-close-pref="exit" aria-pressed="false">退出程序</button>
          <button class="btn btn-ghost btn-sm" data-close-pref="tray" aria-pressed="false">最小化到托盘</button>
        </div>
        <div class="settings-status" id="close-pref-status" role="status" aria-live="polite" aria-atomic="true"></div>
      </section>
      <section class="settings-card">
        <div class="settings-card-head"><div><h3>启动时最小化到托盘</h3><p class="desc">开启后启动不弹主窗口，从托盘左键或再次启动唤起；下次启动生效。</p></div></div>
        <div class="theme-choice segmented" role="group" aria-label="启动时最小化到托盘">
          <button data-start-hidden="off" class="btn btn-ghost btn-sm" aria-pressed="false">否</button>
          <button data-start-hidden="on" class="btn btn-ghost btn-sm" aria-pressed="false">是</button>
        </div>
        <div class="settings-status" id="start-hidden-status" role="status" aria-live="polite" aria-atomic="true"></div>
      </section>
    </div>`;
  panel.querySelectorAll("[data-close-pref]").forEach((btn) => {
    btn.addEventListener("click", () => saveClosePref(btn.dataset.closePref));
  });
  let startHiddenSeq = 0;
  let lastStartHidden = null;
  const paintStartHidden = (val) => {
    panel.querySelectorAll("[data-start-hidden]").forEach((b) => {
      const active = (b.dataset.startHidden === "on") === Boolean(val);
      b.classList.toggle("active", active);
      b.setAttribute("aria-pressed", active ? "true" : "false");
    });
  };
  panel.querySelectorAll("[data-start-hidden]").forEach((btn) => {
    btn.addEventListener("click", async () => {
      const value = btn.dataset.startHidden === "on";
      const status = $("#start-hidden-status");
      const prev = lastStartHidden;
      const reqSeq = ++startHiddenSeq;
      paintStartHidden(value);
      try {
        await inv("set_start_hidden", { value });
        if (reqSeq !== startHiddenSeq) return;
        lastStartHidden = value;
        if (status && status.isConnected) {
          status.textContent = value ? "已开启：下次启动最小化到托盘。" : "已关闭：下次启动正常显示主窗口。";
          status.className = "settings-status ok";
        }
      } catch (e) {
        if (reqSeq !== startHiddenSeq) return;
        if (prev !== null) paintStartHidden(prev);
        if (status && status.isConnected) {
          status.textContent = "保存失败：" + e;
          status.className = "settings-status err";
        }
      }
    });
  });
  if (typeof syncClosePrefControls === "function") syncClosePrefControls();
  const initSeq = ++startHiddenSeq;
  (async () => {
    try {
      const cur = await inv("get_start_hidden");
      if (initSeq !== startHiddenSeq || !panel.isConnected) return;
      lastStartHidden = Boolean(cur);
      paintStartHidden(lastStartHidden);
    } catch (e) {}
  })();
}

/* ---------- B2 快捷键与帮助（含术语表与新手解释） ---------- */
function openGlossary() {
  switchPage("settings", { section: "keys" });
  requestAnimationFrame(() => {
    const card = $("#settings-glossary-card");
    if (card) {
      card.scrollIntoView?.({ block: "start" });
      $("#glossary-search")?.focus?.();
    }
  });
}

function glossaryListHtml(items) {
  if (!items.length) {
    return `<div class="glossary-empty">
      <span>没有匹配的术语。</span>
      <button type="button" class="btn btn-quiet btn-sm" id="btn-glossary-clear">清除筛选</button>
    </div>`;
  }
  return items
    .map((item) => `<article class="glossary-item" data-glossary-id="${esc(item.id)}">
      <div class="glossary-item-head">
        <span class="glossary-tag">${esc(item.short)}</span>
        <h4>${esc(item.title)}</h4>
      </div>
      <p class="glossary-summary">${esc(item.summary)}</p>
      <dl class="glossary-dl">
        <div><dt>口径与读法</dt><dd>${esc(item.howToRead)}</dd></div>
        <div><dt>边界与局限</dt><dd>${esc(item.limits)}</dd></div>
        <div><dt>常见位置</dt><dd>${esc(item.where)}</dd></div>
      </dl>
    </article>`)
    .join("");
}

function renderKeysPanel(panel) {
  const allItems = LM.filterGlossary("");
  panel.innerHTML = `
    ${settingsPageHead("快捷键与术语", "快捷键速查与核心指标口径解释；所有术语仅作事实口径说明，不构成投资建议。", "帮助与系统")}
    <div class="settings-stack">
      <section class="settings-card">
        <div class="settings-card-head"><div><h3>快捷键与常用入口</h3><p class="desc">与实际行为一致的速查；不新增快捷键。</p></div></div>
        <div class="settings-shortcut-grid">
          <div class="rs-kv"><span class="k">F11</span><span class="v">切换全屏（弹层打开时不响应）</span></div>
          <div class="rs-kv"><span class="k">Esc</span><span class="v">退出最上层：弹层优先，其次详情面板，最后退出全屏</span></div>
          <div class="rs-kv"><span class="k">刷新按钮 / 顶部⟳</span><span class="v">重新抓取当日行情（历史缓存保留作回退）</span></div>
          <div class="rs-kv"><span class="k">托盘左键</span><span class="v">打开或唤起主窗口</span></div>
          <div class="rs-kv"><span class="k">托盘右键</span><span class="v">菜单：打开拾穗 / 退出程序</span></div>
          <div class="rs-kv"><span class="k">导入入口</span><span class="v">持仓页「导入」：券商持仓文件 / 截图 OCR</span></div>
          <div class="rs-kv"><span class="k">AI 解读入口</span><span class="v">总览/持仓右上角「AI 解读」，或研判页底部的「AI 解读」卡</span></div>
        </div>
      </section>
      <section class="settings-card" id="settings-glossary-card" aria-label="术语表与新手解释">
        <div class="settings-card-head">
          <div>
            <h3>术语表与新手解释</h3>
            <p class="desc">覆盖 PE 分位、ERP、MA200、折溢价、跟踪误差与风险预算；只说明计算口径与边界，不含买卖指令或收益承诺。</p>
          </div>
          <span class="section-meta" id="glossary-count">${allItems.length} 项</span>
        </div>
        <div class="glossary-toolbar">
          <input id="glossary-search" type="search" placeholder="筛选术语（如 PE、ERP、MA200、折溢价、跟踪误差、风险预算）" aria-label="筛选术语" autocomplete="off" spellcheck="false">
        </div>
        <div class="glossary-grid" id="glossary-list">${glossaryListHtml(allItems)}</div>
      </section>
      <aside class="settings-note">${icon("info")}<span>持仓、AI Key、研判报告与界面偏好都只保存在本机。</span></aside>
    </div>`;
  const search = panel.querySelector("#glossary-search");
  const list = panel.querySelector("#glossary-list");
  const count = panel.querySelector("#glossary-count");
  const renderList = () => {
    const q = search?.value || "";
    const filtered = LM.filterGlossary(q);
    if (list) list.innerHTML = glossaryListHtml(filtered);
    if (count) count.textContent = q.trim() ? `${filtered.length} / ${allItems.length} 项` : `${allItems.length} 项`;
    list?.querySelector("#btn-glossary-clear")?.addEventListener("click", () => {
      if (search) {
        search.value = "";
        renderList();
        search.focus();
      }
    });
  };
  search?.addEventListener("input", renderList);
}

/* ---------- 模型设置（多档案，CC Switch 式主从；1.3.13） ---------- */
const AI_PRESETS = [
  { key: "opencode", name: "OpenCode Go", base_url: "https://opencode.ai/zen/go/v1", note: "OpenCode 订阅网关" },
  { key: "deepseek", name: "DeepSeek", base_url: "https://api.deepseek.com/v1", note: "DeepSeek 开放平台" },
  { key: "openai", name: "OpenAI", base_url: "https://api.openai.com/v1", note: "OpenAI 官方接口" },
  { key: "moonshot", name: "Moonshot", base_url: "https://api.moonshot.cn/v1", note: "Kimi 开放平台" },
  { key: "bigmodel", name: "智谱 BigModel", base_url: "https://open.bigmodel.cn/api/paas/v4", note: "GLM 系列" },
  { key: "dashscope", name: "通义 DashScope", base_url: "https://dashscope.aliyuncs.com/compatible-mode/v1", note: "OpenAI 兼容模式" },
  { key: "siliconflow", name: "硅基流动", base_url: "https://api.siliconflow.cn/v1", note: "SiliconFlow" },
];

function aiProvidersView() {
  return state.aiProviders || { active_id: "", providers: [] };
}

function aiProviderById(id) {
  return AP.findProvider(aiProvidersView().providers, id);
}

function aiDraftFromProvider(provider) {
  return AP.draftFromProvider(provider);
}

/** 唯一丢弃 AI 未保存草稿的状态入口：确认放弃/切主题/换设置分区/退页都回到已保存值。 */
function discardAiDraft() {
  const view = aiProvidersView();
  const next = AP.discardDraft(view, state.aiSelectedId, view.active_id);
  state.aiSelectedId = next.selectedId;
  state.aiDraft = next.draft;
  state.aiDirty = next.dirty;
}

function aiProviderListHtml() {
  const view = aiProvidersView();
  if (state.aiProvidersError) {
    return `<div class="ai-side-empty err">档案读取失败<br><span>${esc(state.aiProvidersError)}</span></div>`;
  }
  if (!view.providers.length) {
    return `<div class="ai-side-empty">还没有接口档案<br><span>点右上角「新增」创建</span></div>`;
  }
  return view.providers
    .map((p) => {
      const current = p.id === view.active_id;
      const selected = p.id === state.aiSelectedId;
      return `<button type="button" class="ai-provider-card${selected ? " selected" : ""}" data-provider-id="${esc(p.id)}"${current ? ' aria-current="true"' : ""}>
        <span class="apc-top"><span class="apc-name" title="${esc(p.name)}">${esc(p.name)}</span>${current ? `<span class="apc-badge">当前</span>` : ""}</span>
        <span class="apc-host" title="${esc(p.base_url)}">${esc(AP.hostOf(p.base_url) || "未设置地址")}</span>
        <span class="apc-meta">
          <span class="apc-model" title="${esc(p.model || "未设置模型")}">${esc(AP.modelLabel(p))}</span>
          <span class="apc-key ${p.has_key ? "ok" : "warn"}">${AP.keyLabel(p)}</span>
        </span>
      </button>`;
    })
    .join("");
}

// 档案变化或重新查询时递增，用于丢弃旧请求的结果；quotaLoading 统计在途请求，避免重复点击。
let quotaSeq = 0;
let quotaLoading = 0;

/** 额度查询是否需要「当前档案 + Key」：不自动查询，只决定按钮可用性与说明文案。 */
function quotaQueryAvailability() {
  const view = aiProvidersView();
  if (!view.providers.length) {
    return { ok: false, reason: "还没有接口档案：先在左侧新增档案并保存 Key，才能查询额度。" };
  }
  const active = view.active_id ? aiProviderById(view.active_id) : null;
  if (!active) return { ok: false, reason: "尚未指定当前档案：先「设为当前」，额度查询跟随当前档案。" };
  if (!active.has_key) return { ok: false, reason: "当前档案缺少 API Key：保存 Key 后才能查询额度。" };
  return { ok: true, reason: "只读取本机凭据与各厂商官方用量接口；不显示、不记录 Token。点击时才查询。" };
}

function syncQuotaQueryButton() {
  const avail = quotaQueryAvailability();
  const btn = $("#btn-quota-query");
  if (btn && btn.isConnected) {
    const disabled = !avail.ok || quotaLoading > 0;
    btn.title = avail.reason;
    btn.setAttribute("aria-disabled", disabled ? "true" : "false");
    if (quotaLoading > 0) btn.setAttribute("aria-busy", "true");
    else btn.removeAttribute("aria-busy");
  }
  const hint = $("#quota-query-hint");
  if (hint && hint.isConnected) hint.textContent = avail.reason;
  const placeholder = $("#quota-not-queried");
  if (placeholder && placeholder.isConnected) {
    placeholder.textContent = avail.ok ? "尚未查询。点击「查询额度」读取各厂商官方用量。" : "尚未查询。" + avail.reason;
  }
}

/** 档案变化后作废已查询的额度（不自动重查，等用户点「查询额度」）。 */
function resetQuotaGrid() {
  quotaSeq += 1;
  state.quotas = null;
  state.quotasAt = 0;
  const grid = $("#quota-grid");
  if (grid && grid.isConnected) {
    grid.removeAttribute("aria-busy");
    grid.innerHTML = `<div class="quota-not-queried" id="quota-not-queried">尚未查询。点击「查询额度」读取各厂商官方用量。</div>`;
  }
  const upd = $("#quota-updated");
  if (upd && upd.isConnected) upd.textContent = "";
  syncQuotaQueryButton();
}

function aiQuotaSectionHtml() {
  const open = state.aiQuotaOpen !== false;
  const avail = quotaQueryAvailability();
  return `<div class="settings-section ai-quota-section">
    <div class="ai-quota-head">
      <button type="button" class="ai-quota-toggle" id="ai-quota-toggle" aria-expanded="${open}" aria-controls="ai-quota-body">
        <span class="ai-quota-caret${open ? " open" : ""}" aria-hidden="true">${icon("chevron", "model-caret-ic")}</span>
        <span class="rs-card-title">模型套餐额度</span>
        <span class="rs-card-sub">OpenCode Go · Codex · Copilot · Claude</span>
      </button>
      <button class="btn btn-quiet btn-sm" id="btn-quota-query" aria-disabled="${avail.ok ? "false" : "true"}" title="${esc(avail.reason)}">${icon("refresh")}查询额度</button>
    </div>
    <div id="ai-quota-body"${open ? "" : " hidden"}>
      <div class="desc" id="quota-query-hint" style="margin-top:10px">${esc(avail.reason)}</div>
      <div id="quota-updated" class="quota-updated" role="status" aria-live="polite" aria-atomic="true" style="margin-top:10px"></div>
      <div id="quota-grid" class="quota-grid" data-render-readonly><div class="quota-not-queried" id="quota-not-queried">${esc(avail.ok ? "尚未查询。点击「查询额度」读取各厂商官方用量。" : "尚未查询。" + avail.reason)}</div></div>
      <div class="quota-foot">OpenCode Go 的用量端点未公开文档，可能随版本变化；Codex 读取 ~/.codex 登录；Copilot 读取 CC Switch 登录；Claude 需要 ~/.claude/.credentials.json。</div>
    </div>
  </div>`;
}

function aiProviderEditorHtml() {
  const draft = state.aiDraft;
  const view = aiProvidersView();
  const provider = draft && draft.id ? aiProviderById(draft.id) : null;
  if (!draft) {
    return `<div class="ai-editor-empty">
      <div class="ae-title">${state.aiProvidersError ? "档案读取失败" : view.providers.length ? "选择左侧档案开始编辑" : "还没有接口档案"}</div>
      <p>${state.aiProvidersError
        ? esc(state.aiProvidersError)
        : "新增档案后填写 Base URL 与 Key；保存后可「设为当前」，AI 解读、每日研判与 OpenCode 额度都会使用当前档案。"}</p>
      <button type="button" class="btn btn-primary btn-sm" id="ai-editor-add">${icon("plus")}新增档案</button>
    </div>`;
  }
  const isActive = !!draft.id && draft.id === view.active_id;
  const keyHint = IS_DEMO
    ? "网页预览不调用模型接口；档案只保存在浏览器本地存储。"
    : provider && provider.has_key
      ? "Key 已保存；留空表示保留"
      : "Key 未配置；可先保存，稍后再填";
  const keyPlaceholder = IS_DEMO
    ? "网页预览不保存 API Key"
    : (draft.id ? "留空表示保留已存 Key" : "粘贴 Key（可稍后再填）");
  const modelListNote = IS_DEMO
    ? keyHint
    : `${keyHint}；可手动输入模型名，或点「获取模型」拉取列表。`;
  const keyDisabled = IS_DEMO ? " disabled aria-describedby=\"ai-key-web-note\"" : "";
  const keyNote = IS_DEMO
    ? `<div class="rs-note" id="ai-key-web-note" style="margin-top:6px">网页预览不会使用或保存 API Key；模型调用仅桌面版支持。</div>`
    : IS_SERVE
      ? `<div class="rs-note" id="ai-key-serve-note" style="margin-top:6px">Key 只保存在本机数据目录 ai_config.json，界面与错误信息不会回显</div>`
      : "";
  const keyAttrs = IS_SERVE
    ? `${keyDisabled} aria-describedby="ai-key-serve-note"`
    : keyDisabled;
  return `<div class="ai-editor-head">
      <div>
        <b>${draft.isNew ? "新增档案" : "编辑档案"}</b>
        <span>${isActive ? "当前档案 · 保存后即时生效" : draft.isNew ? "填写后保存；可再设为当前" : "保存后可在下方「设为当前」"}</span>
      </div>
    </div>
    <div class="form-row"><label for="ai-name">名称</label><input id="ai-name" maxlength="60" placeholder="例如：公司网关 / 我的 OpenAI" value="${esc(draft.name)}" autocomplete="off"></div>
    <div class="form-row"><label for="ai-url">API Base URL</label><input id="ai-url" placeholder="https://api.example.com/v1" value="${esc(draft.base_url)}" autocomplete="off" spellcheck="false"></div>
    <div class="form-row"><label for="ai-key">API Key</label><input id="ai-key" type="password" placeholder="${keyPlaceholder}" value="" autocomplete="off"${keyAttrs}>${keyNote}</div>
    <div class="form-row">
      <label for="ai-model">模型</label>
      <div class="model-row">
        <div class="model-field" id="ai-model-field">
          <input id="ai-model" placeholder="deepseek-v4.1-flash" value="${esc(draft.model)}" autocomplete="off" spellcheck="false">
          <button type="button" class="model-caret" id="ai-model-caret" aria-label="从已获取的模型中选择" aria-expanded="false" aria-controls="ai-model-pop" aria-haspopup="dialog" disabled>${icon("chevron", "model-caret-ic")}</button>
          <div class="model-pop" id="ai-model-pop" role="dialog" aria-label="选择模型" hidden>
            <div class="model-pop-head">
              <span class="model-pop-title">选择模型</span>
              <span class="model-pop-count" id="ai-model-pop-count"></span>
              <span class="spacer"></span>
              <button type="button" class="btn btn-quiet btn-sm" id="ai-model-refresh">${icon("refresh")}刷新</button>
            </div>
            <input id="ai-model-search" class="model-pop-search" type="text" placeholder="搜索模型 ID" autocomplete="off" spellcheck="false" aria-label="搜索模型" role="combobox" aria-expanded="true" aria-controls="ai-model-list" aria-autocomplete="list">
            <ul class="model-pop-list" id="ai-model-list" role="listbox" aria-label="可用模型"></ul>
            <div class="model-pop-empty" id="ai-model-pop-empty" hidden>没有匹配的模型</div>
          </div>
        </div>
        <button class="btn btn-ghost btn-sm" id="ai-fetch-models">${icon("refresh")}获取模型</button>
      </div>
      <div class="rs-note" id="ai-model-list-note" style="margin-top:6px">${modelListNote}</div>
    </div>
    <div class="settings-status" id="ai-editor-status" role="status" aria-live="polite" aria-atomic="true"></div>
    <div class="setting-actions ai-editor-actions">
      <button class="btn btn-primary btn-sm" id="ai-save">${icon("check")}保存</button>
      <button class="btn btn-ghost btn-sm" id="ai-test">测试连接</button>
      <button class="btn btn-ghost btn-sm" id="ai-set-active"${!draft.id || isActive ? ' aria-disabled="true"' : ""}>${isActive ? "已是当前" : "设为当前"}</button>
      <span class="spacer"></span>
      <button class="btn btn-quiet btn-sm" id="ai-duplicate">复制</button>
      <button class="btn btn-quiet btn-sm" id="ai-delete"${!draft.id ? ' aria-disabled="true"' : ""}>删除</button>
    </div>`;
}

/** 只读档案清单/额度按钮状态：显式状态切换时重绘列表（把焦点还给同一档案卡）。 */
function applyAiProvidersReadOnlyState(opts = {}) {
  const listEl = $("#ai-provider-list");
  if (listEl) {
    const active = document.activeElement;
    const card = active && listEl.contains?.(active) ? active.closest?.("[data-provider-id]") : null;
    const focusId = card?.dataset?.providerId || "";
    if (opts.allowFocusedRedraw) listEl.innerHTML = aiProviderListHtml();
    else writeReadOnlyHtml(listEl, aiProviderListHtml());
    if (focusId) {
      Array.from(listEl.querySelectorAll("[data-provider-id]"))
        .find((el) => el.dataset.providerId === focusId)?.focus?.({ preventScroll: true });
    }
  }
  const view = aiProvidersView();
  const countEl = $("#ai-provider-count");
  if (countEl) {
    const active = AP.activeProvider(view.providers, view.active_id);
    countEl.textContent = view.providers.length
      ? `${view.providers.length} 个档案${active ? ` · 当前 ${active.name}` : ""}`
      : "";
  }
  // 档案变化（异步加载/保存/切换/删除）后同步额度按钮的可用性与说明；不发起查询。
  syncQuotaQueryButton();
}

/** T3：AI 设置后台只读刷新只更新清单/计数/额度按钮，绝不触碰编辑区或其草稿。 */
function refreshAiSettingsReadOnly() {
  if (currentPage !== "settings" || state.settingsSection !== "ai") return false;
  const listEl = $("#ai-provider-list");
  if (!listEl) return false;
  writeReadOnlyHtml(listEl, aiProviderListHtml());
  const countEl = $("#ai-provider-count");
  if (countEl) {
    const view = aiProvidersView();
    const active = AP.activeProvider(view.providers, view.active_id);
    countEl.textContent = view.providers.length
      ? `${view.providers.length} 个档案${active ? ` · 当前 ${active.name}` : ""}`
      : "";
  }
  syncQuotaQueryButton();
  return true;
}

/**
 * 显式状态变更后的同步入口（加载/选中/放弃草稿/保存/设为当前/复制/删除）。
 * 编辑区刷新必须由 canRedrawEditor 守卫：有草稿或焦点在编辑区内时默认跳过，
 * 仅显式且状态已重置的动作传 { forceEditor: true }。
 */
function applyAiProvidersState(opts = {}) {
  applyAiProvidersReadOnlyState({ allowFocusedRedraw: true });
  const editor = $("#ai-provider-editor");
  if (!editor) return;
  const active = document.activeElement;
  const activeInside = !!(active && editor.contains?.(active));
  if (VM.canRedrawEditor({ force: !!opts.forceEditor, dirty: !!state.aiDirty, activeInside })) {
    editor.innerHTML = aiProviderEditorHtml();
    bindAiEditor(editor);
  }
}

let aiProvidersSeq = 0;
async function reloadAiProviders(preferredId) {
  const seq = ++aiProvidersSeq;
  try {
    const nextView = AP.normalizeView(await inv("list_ai_providers"));
    if (seq !== aiProvidersSeq) return;
    state.aiProviders = nextView;
    state.aiProvidersError = "";
  } catch (e) {
    if (seq !== aiProvidersSeq) return;
    state.aiProviders = { active_id: "", providers: [] };
    state.aiProvidersError = String(e);
  }
  const editor = $("#ai-provider-editor");
  const active = document.activeElement;
  const activeInside = !!(editor && active && editor.contains?.(active));
  if (state.aiDirty || activeInside) {
    applyAiProvidersReadOnlyState();
    return;
  }
  const view = aiProvidersView();
  state.aiSelectedId = AP.pickSelection(view.providers, preferredId ?? state.aiSelectedId, view.active_id);
  state.aiDraft = aiDraftFromProvider(aiProviderById(state.aiSelectedId));
  state.aiDirty = false;
  applyAiProvidersState({ forceEditor: true });
}

async function selectAiProvider(id) {
  if (!id || id === state.aiSelectedId) return;
  if (state.aiDirty && !(await confirm("当前档案有未保存修改，切换将丢弃这些修改。继续？"))) return;
  state.aiSelectedId = id;
  state.aiDraft = aiDraftFromProvider(aiProviderById(id));
  state.aiDirty = false;
  applyAiProvidersState({ forceEditor: true });
}

function startNewAiDraft(preset) {
  state.aiSelectedId = "";
  state.aiDraft = AP.normalizeDraft({
    name: preset?.name || "",
    base_url: preset?.base_url || "",
    model: "",
    api_key: "",
  });
  state.aiDirty = false;
  applyAiProvidersState({ forceEditor: true });
  $("#ai-name")?.focus();
}

function openAiPresetSheet() {
  const presetCards = AI_PRESETS.map((p) => `<button type="button" class="ai-preset-card" data-preset-key="${p.key}">
      <b>${esc(p.name)}</b>
      <span>${esc(AP.hostOf(p.base_url))}</span>
      <em>${esc(p.note)}</em>
    </button>`).join("");
  openSheet(`${sheetHead("新增接口档案")}
    <div class="ai-preset-lead">选择预设只预填名称与 Base URL；Key 与模型在编辑区填写。端点以服务商文档为准，可修改；本地/内网地址本轮不支持。</div>
    <div class="ai-preset-grid">
      <button type="button" class="ai-preset-card custom" data-preset-key="">
        <b>自定义配置</b>
        <span>手动填写 Base URL</span>
        <em>任意 OpenAI 兼容接口</em>
      </button>
      ${presetCards}
    </div>
    <div class="sheet-actions"><span class="spacer"></span><button class="btn btn-ghost" id="ai-preset-cancel">取消</button></div>`);
  $("#ai-preset-cancel")?.addEventListener("click", () => requestCloseSheet());
  document.querySelectorAll("#sheet [data-preset-key]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const preset = AI_PRESETS.find((p) => p.key === btn.dataset.presetKey);
      closeSheet();
      startNewAiDraft(preset || null);
    });
  });
}

function renderAiPackagePanel(panel) {
  const aiPanelDesc = IS_DEMO
    ? "管理多条 OpenAI 兼容接口档案；档案只保存在浏览器本地存储；网页预览不调用模型接口。"
    : IS_SERVE
      ? "管理多条 OpenAI 兼容接口档案；AI 解读、测试连接、每日研判与 OpenCode 额度都使用「当前」档案。Key 只保存在本机数据目录 ai_config.json，界面与错误信息不会回显。"
      : "管理多条 OpenAI 兼容接口档案；AI 解读、测试连接、每日研判与 OpenCode 额度都使用「当前」档案。Key 只保存在本机 ai_config.json，界面与错误信息不会回显。";
  panel.innerHTML = `
    ${settingsPageHead("AI 模型与额度", aiPanelDesc, "服务与数据")}
    <section class="settings-card settings-card-ai">
      <div class="ai-provider-layout">
        <aside class="ai-provider-side" aria-label="接口档案">
          <div class="ai-side-head">
            <span>接口档案</span>
            <button type="button" class="btn btn-ghost btn-sm" id="ai-provider-add">${icon("plus")}新增</button>
          </div>
          <div class="ai-provider-list" id="ai-provider-list" data-render-readonly role="group" aria-label="接口档案列表"><div class="ai-side-empty">读取档案…</div></div>
          <div class="ai-side-foot" id="ai-provider-count"></div>
        </aside>
        <section class="ai-provider-main" id="ai-provider-editor" data-render-form></section>
      </div>
    </section>
    <section class="settings-card settings-card-quota">${aiQuotaSectionHtml()}</section>`;
  $("#ai-provider-add")?.addEventListener("click", async () => {
    if (state.aiDirty && !(await confirm("当前档案有未保存修改，新增将丢弃这些修改。继续？"))) return;
    openAiPresetSheet();
  });
  $("#ai-provider-list")?.addEventListener("click", (e) => {
    const card = e.target.closest("[data-provider-id]");
    if (card) selectAiProvider(card.dataset.providerId);
  });
  $("#ai-quota-toggle")?.addEventListener("click", () => {
    state.aiQuotaOpen = state.aiQuotaOpen === false;
    const body = $("#ai-quota-body");
    const toggle = $("#ai-quota-toggle");
    if (body) body.hidden = !state.aiQuotaOpen;
    if (toggle) {
      toggle.setAttribute("aria-expanded", String(state.aiQuotaOpen));
      toggle.querySelector(".ai-quota-caret")?.classList.toggle("open", state.aiQuotaOpen);
    }
    // 展开/收起不查询额度：只有「查询额度」按钮会请求（进入设置 0 次请求）。
  });
  $("#btn-quota-query")?.addEventListener("click", () => {
    if ($("#btn-quota-query")?.getAttribute("aria-disabled") === "true") return;
    loadQuotas(true);
  });
  // 已有查询结果时直接展示缓存（这里不发起请求）；否则保持「尚未查询」占位。
  if (Array.isArray(state.quotas)) renderQuotaCards(state.quotas);
  syncQuotaQueryButton();
  if (state.aiProviders) applyAiProvidersState({ forceEditor: true });
  else reloadAiProviders();
}

function closeOpenModelPop() {
  const pop = document.getElementById("ai-model-pop");
  if (!pop || !pop.isConnected || pop.hidden) return false;
  if (typeof pop._closePicker === "function") {
    pop._closePicker();
  } else {
    pop.hidden = true;
    const caret = document.getElementById("ai-model-caret");
    caret?.classList.remove("open");
    caret?.setAttribute("aria-expanded", "false");
    document.getElementById("ai-model-search")?.setAttribute("aria-expanded", "false");
  }
  const caret = document.getElementById("ai-model-caret");
  const modelInput = document.getElementById("ai-model");
  const active = document.activeElement;
  if (pop.contains(active) || active === caret) {
    if (caret && !caret.disabled) caret.focus();
    else modelInput?.focus?.();
  } else if (active === modelInput) {
    modelInput.focus();
  }
  return true;
}

/* ---- 模型选择器（输入框 + 箭头 + 可搜索列表，编辑区内复用） ---- */
function bindModelPicker(opts) {
  const { modelInput, caretBtn, pop, searchInput, listEl, emptyEl, countEl } = opts;
  let activeIndex = -1;
  let visible = [];
  const currentModels = () => (typeof opts.getModels === "function" ? opts.getModels() || [] : []);

  const popOpen = () => pop && pop.isConnected && !pop.hidden;
  const closePop = () => {
    if (!pop || !pop.isConnected || pop.hidden) return;
    pop.hidden = true;
    caretBtn?.classList.remove("open");
    caretBtn?.setAttribute("aria-expanded", "false");
    searchInput?.setAttribute("aria-expanded", "false");
  };
  if (pop) pop._closePicker = closePop;
  const renderList = () => {
    if (!listEl || !listEl.isConnected) return;
    const models = currentModels();
    const query = (searchInput?.value || "").trim().toLowerCase();
    visible = query ? models.filter((m) => m.toLowerCase().includes(query)) : models.slice();
    const current = modelInput.value.trim();
    if (visible.length && activeIndex >= visible.length) activeIndex = visible.length - 1;
    listEl.innerHTML = visible
      .map((id, i) => `<li role="option" id="ai-model-opt-${i}" data-model-id="${esc(id)}"
        aria-selected="${id === current}" class="${i === activeIndex ? "active" : ""}${id === current ? " selected" : ""}">
        <span class="model-opt-id" title="${esc(id)}">${esc(id)}</span>
        ${id === current ? `<span class="model-opt-check" aria-hidden="true">${icon("check")}</span>` : ""}
      </li>`)
      .join("");
    if (emptyEl && emptyEl.isConnected) emptyEl.hidden = visible.length > 0;
    if (countEl && countEl.isConnected) {
      countEl.textContent = query ? `${visible.length}/${models.length}` : `${models.length} 个`;
    }
    if (searchInput && searchInput.isConnected) {
      if (activeIndex >= 0 && visible[activeIndex]) {
        searchInput.setAttribute("aria-activedescendant", `ai-model-opt-${activeIndex}`);
      } else {
        searchInput.removeAttribute("aria-activedescendant");
      }
    }
  };
  const openPop = (focusSearch = false) => {
    if (!pop || !pop.isConnected || !currentModels().length) return;
    pop.hidden = false;
    caretBtn?.classList.add("open");
    caretBtn?.setAttribute("aria-expanded", "true");
    searchInput?.setAttribute("aria-expanded", "true");
    activeIndex = -1;
    renderList();
    if (focusSearch && searchInput && searchInput.isConnected) {
      searchInput.focus();
      searchInput.select();
    }
  };
  const chooseModel = (id) => {
    if (!modelInput.isConnected) return;
    modelInput.value = id;
    closePop();
    modelInput.focus();
    if (typeof opts.onChoose === "function") opts.onChoose(id);
  };
  const moveActive = (delta) => {
    if (!visible.length) return;
    activeIndex = activeIndex < 0
      ? (delta > 0 ? 0 : visible.length - 1)
      : (activeIndex + delta + visible.length) % visible.length;
    renderList();
    document.getElementById(`ai-model-opt-${activeIndex}`)?.scrollIntoView({ block: "nearest" });
  };
  const refresh = () => {
    const models = currentModels();
    if (caretBtn && caretBtn.isConnected) {
      caretBtn.disabled = !models.length;
      caretBtn.title = models.length ? `从 ${models.length} 个已获取的模型中选择` : "先点「获取模型」拉取列表";
    }
    if (!models.length) closePop();
    else if (popOpen()) renderList();
  };

  caretBtn?.addEventListener("click", () => {
    if (!currentModels().length) return;
    if (popOpen()) closePop();
    else openPop(true);
  });
  modelInput.addEventListener("keydown", (e) => {
    if (e.key === "ArrowDown" && currentModels().length) {
      e.preventDefault();
      if (!popOpen()) openPop(false);
      moveActive(1);
    } else if (e.key === "Escape" && popOpen()) {
      e.preventDefault();
      closePop();
      modelInput.focus();
    }
  });
  searchInput?.addEventListener("input", () => {
    activeIndex = -1;
    renderList();
  });
  searchInput?.addEventListener("keydown", (e) => {
    if (e.key === "ArrowDown") {
      e.preventDefault();
      moveActive(1);
    } else if (e.key === "ArrowUp") {
      e.preventDefault();
      moveActive(-1);
    } else if (e.key === "Enter") {
      e.preventDefault();
      if (activeIndex >= 0 && visible[activeIndex]) chooseModel(visible[activeIndex]);
    } else if (e.key === "Escape") {
      e.preventDefault();
      closePop();
      modelInput.focus();
    }
  });
  // 阻止非焦点的选项列表 mousedown 提前触发 focusout 导致点击选中丢失
  listEl?.addEventListener("mousedown", (e) => e.preventDefault());
  pop?.addEventListener("mousedown", (e) => {
    if (e.target !== searchInput && !e.target.closest?.("button")) e.preventDefault();
  });
  listEl?.addEventListener("click", (e) => {
    const row = e.target.closest("[data-model-id]");
    if (row) chooseModel(row.dataset.modelId);
  });
  listEl?.addEventListener("mousemove", (e) => {
    const row = e.target.closest("[data-model-id]");
    if (!row) return;
    const idx = visible.indexOf(row.dataset.modelId);
    if (idx >= 0 && idx !== activeIndex) {
      activeIndex = idx;
      renderList();
    }
  });
  const fieldEl = pop?.closest?.("#ai-model-field") || document.getElementById("ai-model-field");
  fieldEl?.addEventListener("focusout", (e) => {
    if (!popOpen()) return;
    const next = e.relatedTarget;
    if (next && fieldEl.contains(next)) return;
    closePop();
  });
  const onDocClick = (e) => {
    if (!pop.isConnected) {
      document.removeEventListener("click", onDocClick, true);
      return;
    }
    if (!pop.hidden && !e.target.closest("#ai-model-field")) closePop();
  };
  document.addEventListener("click", onDocClick, true);
  return { refresh, open: () => openPop(true), close: closePop };
}

function bindAiEditor(editor) {
  if (!state.aiDraft) {
    $("#ai-editor-add")?.addEventListener("click", openAiPresetSheet);
    return;
  }
  const nameInput = $("#ai-name");
  const urlInput = $("#ai-url");
  const keyInput = $("#ai-key");
  const modelInput = $("#ai-model");
  const saveBtn = $("#ai-save");
  const testBtn = $("#ai-test");
  const fetchBtn = $("#ai-fetch-models");
  const activeBtn = $("#ai-set-active");
  const dupBtn = $("#ai-duplicate");
  const delBtn = $("#ai-delete");
  const note = $("#ai-model-list-note");
  const status = $("#ai-editor-status");
  if (!nameInput || !urlInput || !keyInput || !modelInput) return;

  const setStatus = (text, cls = "settings-status") => {
    if (status && status.isConnected) {
      status.textContent = text;
      status.className = cls;
    }
  };
  const setNote = (text, cls = "rs-note") => {
    if (note && note.isConnected) {
      note.textContent = text;
      note.className = cls;
    }
  };
  const syncDraft = () => {
    state.aiDraft = {
      ...state.aiDraft,
      name: nameInput.value,
      base_url: urlInput.value,
      model: modelInput.value,
      api_key: keyInput.value,
    };
  };
  const clearFieldError = (el) => {
    el?.removeAttribute("aria-invalid");
    if (el?.getAttribute("aria-describedby") === "ai-editor-status") {
      el.removeAttribute("aria-describedby");
    }
  };
  const markDirty = (e) => {
    if (e?.target) clearFieldError(e.target);
    syncDraft();
    state.aiDirty = true;
  };
  [nameInput, keyInput, modelInput].forEach((el) => el.addEventListener("input", markDirty));
  urlInput.addEventListener("input", (e) => {
    markDirty(e);
    picker.refresh();
  });

  const picker = bindModelPicker({
    modelInput,
    caretBtn: $("#ai-model-caret"),
    pop: $("#ai-model-pop"),
    searchInput: $("#ai-model-search"),
    listEl: $("#ai-model-list"),
    emptyEl: $("#ai-model-pop-empty"),
    countEl: $("#ai-model-pop-count"),
    getModels: () => {
      const base = urlInput.value.trim().replace(/\/+$/, "");
      return state.aiModelsByBase[base] || [];
    },
    onChoose: () => {
      syncDraft();
      state.aiDirty = true;
    },
  });
  picker.refresh();

  const busySelectors = ["#ai-save", "#ai-test", "#ai-fetch-models", "#ai-model-refresh", "#ai-set-active", "#ai-duplicate", "#ai-delete"];
  const syncEditorActionStates = () => {
    const view = aiProvidersView();
    const activeButton = $("#ai-set-active");
    if (activeButton && activeButton.isConnected) {
      if (!state.aiDraft?.id || state.aiDraft.id === view.active_id) {
        activeButton.setAttribute("aria-disabled", "true");
      } else {
        activeButton.removeAttribute("aria-disabled");
      }
    }
    const deleteButton = $("#ai-delete");
    if (deleteButton && deleteButton.isConnected) {
      if (!state.aiDraft?.id) deleteButton.setAttribute("aria-disabled", "true");
      else deleteButton.removeAttribute("aria-disabled");
    }
  };
  const setBusy = (busy) => {
    state.aiBusy = busy;
    // 重新渲染后旧引用会断开：按选择器更新当前 DOM，避免新按钮永久禁用。
    busySelectors.forEach((sel) => setBusyButton($(sel), busy));
    if (!busy) syncEditorActionStates();
  };
  setBusy(!!state.aiBusy);

  const readDraft = () => AP.normalizeDraft({
    id: state.aiDraft.id,
    name: nameInput.value,
    base_url: urlInput.value,
    model: modelInput.value,
    api_key: keyInput.value,
    isNew: state.aiDraft.isNew,
  });

  const draftSnapshotKey = (d) => JSON.stringify([d.id, d.name, d.base_url, d.model, d.api_key]);
  const doFetch = async (autoOpen = true) => {
    if (state.aiBusy) return;
    const draft = readDraft();
    const sentKey = draft.base_url;
    if (!draft.base_url) {
      setNote("请先填写 API Base URL，再获取模型列表。", "rs-note err");
      return;
    }
    setBusy(true);
    setNote("正在获取模型列表…");
    try {
      const list = await inv("fetch_ai_models", {
        providerId: draft.id || null,
        baseUrl: draft.base_url,
        apiKey: draft.api_key,
      });
      state.aiModelsByBase[sentKey] = list;
      if (!urlInput.isConnected || currentPage !== "settings" || state.settingsSection !== "ai") return;
      picker.refresh();
      setNote(`已获取 ${list.length} 个模型，点输入框右侧箭头直接选择，或继续手动输入。`);
      const focusNow = document.activeElement;
      const focusInsideEditor = !!(editor && focusNow && editor.contains?.(focusNow));
      if (autoOpen && list.length && focusInsideEditor) picker.open();
    } catch (e) {
      setNote("获取失败：" + String(e) + "；可手动输入模型名。", "rs-note err");
    } finally {
      setBusy(false);
    }
  };
  fetchBtn?.addEventListener("click", () => doFetch(true));
  $("#ai-model-refresh")?.addEventListener("click", () => doFetch(false));

  saveBtn?.addEventListener("click", async () => {
    if (state.aiBusy) return;
    clearFieldError(nameInput);
    clearFieldError(urlInput);
    const checked = AP.validateDraft(readDraft());
    if (!checked.ok) {
      if (checked.errors.name) {
        nameInput.setAttribute("aria-invalid", "true");
        nameInput.setAttribute("aria-describedby", "ai-editor-status");
      }
      if (checked.errors.base_url) {
        urlInput.setAttribute("aria-invalid", "true");
        urlInput.setAttribute("aria-describedby", "ai-editor-status");
      }
      setStatus(Object.values(checked.errors)[0], "settings-status err");
      (checked.errors.name ? nameInput : urlInput).focus();
      return;
    }
    const d = checked.draft;
    const sentKey = draftSnapshotKey(d);
    setBusy(true);
    setStatus("正在保存档案…");
    try {
      const view = AP.normalizeView(await inv("save_ai_provider", {
        provider: { id: d.id, name: d.name, base_url: d.base_url, api_key: d.api_key, model: d.model },
      }));
      state.aiProviders = view;
      state.aiProvidersError = "";
      const savedId = d.id || (view.providers[view.providers.length - 1]?.id ?? "");
      state.quotasAt = 0;
      resetQuotaGrid();
      if (!editor.isConnected || currentPage !== "settings" || state.settingsSection !== "ai" || draftSnapshotKey(readDraft()) !== sentKey) {
        applyAiProvidersReadOnlyState();
        return;
      }
      state.aiSelectedId = savedId;
      state.aiDraft = aiDraftFromProvider(aiProviderById(savedId));
      state.aiDirty = false;
      applyAiProvidersState({ forceEditor: true });
      const fresh = $("#ai-editor-status");
      if (fresh && fresh.isConnected) {
        fresh.textContent = "已保存到本机。";
        fresh.className = "settings-status ok";
      }
    } catch (e) {
      setStatus("保存失败：" + e, "settings-status err");
    } finally {
      setBusy(false);
    }
  });

  testBtn?.addEventListener("click", async () => {
    if (state.aiBusy) return;
    const d = readDraft();
    if (!d.base_url || !d.model) {
      setStatus("请先填写 Base URL 与模型。", "settings-status err");
      return;
    }
    if (!d.api_key && !(d.id && aiProviderById(d.id)?.has_key)) {
      setStatus("请先填写 API Key（或保存后使用已存 Key）。", "settings-status err");
      return;
    }
    setBusy(true);
    setStatus("正在连接…");
    try {
      const text = await inv("ai_chat", {
        prompt: "这是连接测试，请只回复四个字：连接成功",
        base_url: d.base_url,
        api_key: d.api_key,
        model: d.model,
        provider_id: d.id || null,
      });
      setStatus(`连接成功：${String(text).slice(0, 80)}`, "settings-status ok");
    } catch (e) {
      setStatus("连接失败：" + e, "settings-status err");
    } finally {
      setBusy(false);
    }
  });

  activeBtn?.addEventListener("click", async () => {
    const d = readDraft();
    if (!d.id || d.id === aiProvidersView().active_id || state.aiBusy) return;
    const sentKey = draftSnapshotKey(d);
    if (state.aiDirty && !(await confirm("当前修改尚未保存，切换当前档案会丢弃这些修改。继续？"))) return;
    setBusy(true);
    setStatus("正在切换当前档案…");
    try {
      state.aiProviders = AP.normalizeView(await inv("set_active_ai_provider", { id: d.id }));
      state.quotasAt = 0;
      resetQuotaGrid();
      if (!editor.isConnected || currentPage !== "settings" || state.settingsSection !== "ai" || draftSnapshotKey(readDraft()) !== sentKey) {
        applyAiProvidersReadOnlyState();
        return;
      }
      state.aiDraft = aiDraftFromProvider(aiProviderById(d.id));
      state.aiDirty = false;
      applyAiProvidersState({ forceEditor: true });
      const fresh = $("#ai-editor-status");
      if (fresh && fresh.isConnected) {
        fresh.textContent = "已设为当前档案。";
        fresh.className = "settings-status ok";
      }
    } catch (e) {
      setStatus("切换失败：" + e, "settings-status err");
    } finally {
      setBusy(false);
    }
  });

  dupBtn?.addEventListener("click", async () => {
    if (state.aiBusy) return;
    const d = readDraft();
    state.aiSelectedId = "";
    state.aiDraft = AP.normalizeDraft({
      name: (d.name || "未命名档案") + " 副本",
      base_url: d.base_url,
      model: d.model,
      api_key: "",
    });
    state.aiDirty = true;
    applyAiProvidersState({ forceEditor: true });
    const fresh = $("#ai-editor-status");
    if (fresh && fresh.isConnected) {
      fresh.textContent = "已复制为草稿：Key 需重新填写，保存后生效。";
      fresh.className = "settings-status";
    }
    $("#ai-name")?.focus();
  });

  delBtn?.addEventListener("click", async () => {
    const d = readDraft();
    if (!d.id || state.aiBusy) return;
    const sentKey = draftSnapshotKey(d);
    const view = aiProvidersView();
    const isActive = d.id === view.active_id;
    const last = view.providers.length <= 1;
    if (state.aiDirty && !(await confirm("有未保存修改；删除的是已保存档案，修改会一并丢弃。继续？"))) return;
    const message = isActive
      ? (last
        ? "删除最后一个档案后会回到未配置状态，AI 解读将退化为模板。确定删除？"
        : "这是当前档案；删除后会自动切换到剩余第一个。确定删除？")
      : `删除档案「${d.name || d.id}」？`;
    if (!(await confirm(message))) return;
    setBusy(true);
    try {
      state.aiProviders = AP.normalizeView(await inv("delete_ai_provider", { id: d.id }));
      state.aiProvidersError = "";
      state.quotasAt = 0;
      resetQuotaGrid();
      if (!editor.isConnected || currentPage !== "settings" || state.settingsSection !== "ai" || draftSnapshotKey(readDraft()) !== sentKey) {
        if (state.aiSelectedId === d.id) {
          state.aiSelectedId = AP.pickSelection(state.aiProviders.providers, "", state.aiProviders.active_id);
        }
        applyAiProvidersReadOnlyState();
        return;
      }
      state.aiSelectedId = AP.pickSelection(state.aiProviders.providers, "", state.aiProviders.active_id);
      state.aiDraft = aiDraftFromProvider(aiProviderById(state.aiSelectedId));
      state.aiDirty = false;
      applyAiProvidersState({ forceEditor: true });
      const fresh = $("#ai-editor-status");
      if (fresh && fresh.isConnected) {
        fresh.textContent = "已删除档案。";
        fresh.className = "settings-status ok";
      }
      const nextCard = document.querySelector("#ai-provider-list [data-provider-id]");
      if (nextCard) nextCard.focus();
      else $("#ai-provider-add")?.focus();
    } catch (e) {
      setStatus("删除失败：" + e, "settings-status err");
    } finally {
      setBusy(false);
    }
  });
}

/* ---------- 额度（设置 · 模型设置内渲染） ---------- */
const QUOTA_META = {
  opencode_go: { mark: "OC", cls: "q-opencode" },
  codex: { mark: "CX", cls: "q-codex" },
  copilot: { mark: "CP", cls: "q-copilot" },
  claude: { mark: "CL", cls: "q-claude" },
};

/* ---------- AI 解读卡（研判页，1.3.12.3 从 AI 工作台迁入） ---------- */
function aiReviewCardHtml() {
  return `<section class="rs-card ai-review-card">
    <div class="rs-card-head">
      <span class="rs-card-title">AI 解读</span>
      <span class="rs-card-sub">结构化证据 → 可读研判</span>
      <span class="spacer"></span>
      <span class="ai-review-model" id="ai-review-default-model">读取中…</span>
    </div>
    <div class="rs-note" id="ai-outbound-scope">${esc(RM.aiOutboundNote())}</div>
    <div class="rs-note">Key 只发往你在设置里配置的接口；解读只解释证据与缺口（状态/原因码/截至日期），不提供加减仓、仓位比例或买卖时点。</div>
    <div class="setting-actions" style="margin-top:14px">
      <button class="btn btn-primary btn-sm" id="ai-open-review">${icon("sparkle")}打开 AI 解读</button>
      <button class="btn btn-quiet btn-sm" id="ai-review-goto-settings">${icon("gear")}模型设置</button>
    </div>
  </section>`;
}

function wireAiReviewCard() {
  (async () => {
    try {
      const view = AP.normalizeView(await inv("list_ai_providers"));
      const provider = AP.activeProvider(view.providers, view.active_id);
      const el = $("#ai-review-default-model");
      if (el && el.isConnected) {
        el.textContent = provider && provider.has_key
          ? `${provider.name} · ${provider.model || "未设置模型"}`
          : "未配置 · 解读走模板兜底";
      }
    } catch (e) {
      const el = $("#ai-review-default-model");
      if (el && el.isConnected) el.textContent = "读取失败";
    }
  })();
  $("#ai-open-review")?.addEventListener("click", () => openAiReview());
  $("#ai-review-goto-settings")?.addEventListener("click", () => navigate("settings", { section: "ai" }));
}

async function loadQuotas(force = false) {
  const grid = $("#quota-grid");
  if (!grid) return;
  if (!force && state.quotas && Date.now() - state.quotasAt < 60000) {
    renderQuotaCards(state.quotas);
    return;
  }
  const seq = ++quotaSeq;
  quotaLoading += 1;
  syncQuotaQueryButton();
  grid.setAttribute("aria-busy", "true");
  grid.innerHTML = `<div class="quota-loading">正在读取本机额度…</div>`;
  try {
    const cards = await inv("fetch_quotas");
    // 档案在请求期间变化或又发起了新查询：旧结果直接丢弃，不覆盖当前界面。
    if (seq !== quotaSeq) return;
    state.quotas = Array.isArray(cards) ? cards : [];
    state.quotasAt = Date.now();
    renderQuotaCards(state.quotas);
  } catch (e) {
    if (seq !== quotaSeq) return;
    writeReadOnlyHtml(grid, `<div class="quota-error" role="alert" aria-atomic="true">读取失败：${esc(String(e))}</div>`);
  } finally {
    quotaLoading -= 1;
    if (seq === quotaSeq && grid.isConnected) grid.removeAttribute("aria-busy");
    syncQuotaQueryButton();
  }
}

/** A6：区分额度状态与真实失败；只有传输/鉴权/解析失败才折叠原始 note。 */
const QUOTA_TECHNICAL_KINDS = new Set(["network", "auth", "http", "parse", "unknown"]);

function quotaStateKind(card) {
  // status="empty" 表示未配置/未登录（如「未检测到登录」「未配置 AI Key」「非 OpenCode 配置」），
  // 不是失败；必须先于文本匹配返回，否则含「登录」的说明会被误判为鉴权失败。
  if (card.status === "empty") return "none";
  const text = String(card.status_text || "");
  if (text.includes("已用完")) return "used_up";
  if (text.includes("无额度数据")) return "no_data";
  if (text.includes("未订阅")) return "no_plan";
  if (text.includes("网络错误")) return "network";
  if (text.includes("Key 无效")) return "auth";
  if (/HTTP\s*\d+/.test(text)) return "http";
  if (text.includes("响应格式异常")) return "parse";
  if (text.includes("失效") || text.includes("登录")) return "auth";
  return card.status === "error" ? "unknown" : "none";
}

function quotaShortNote(card, kind) {
  const k = kind || quotaStateKind(card);
  if (k === "used_up") return "本期额度已用完，等待重置后可继续使用。";
  if (k === "no_data") return "暂无额度数据。";
  if (k === "no_plan") return "当前账号没有该套餐订阅。";
  if (k === "network") return "网络连接失败，请检查网络或稍后重试。";
  if (k === "auth") return "API Key 无效或登录已失效，请重新配置后重试。";
  if (k === "http") return "厂商接口返回异常，可展开技术细节排查。";
  if (k === "parse") return "厂商返回格式异常，可展开技术细节排查。";
  if (k === "unknown") return "读取失败，可展开技术细节查看原因。";
  return "";
}

function renderQuotaCards(cards) {
  const grid = $("#quota-grid");
  if (!grid) return;
  const upd = $("#quota-updated");
  if (upd) {
    const ts = Math.max(0, ...cards.map((c) => c.updated_at || 0));
    upd.textContent = ts
      ? `更新于 ${new Date(ts * 1000).toLocaleTimeString("zh-CN", { hour: "2-digit", minute: "2-digit" })}`
      : "";
  }
  if (!cards.length) {
    writeReadOnlyHtml(grid, `<div class="quota-loading">没有可读取的额度来源。</div>`);
    return;
  }
  writeReadOnlyHtml(grid, cards.map((c) => {
    const meta = QUOTA_META[c.id] || { mark: (c.name || "?").slice(0, 2), cls: "" };
    const status = c.status || "empty";
    const wins = (c.windows || []).map((w) => {
      const rawRem = w.remaining_pct == null ? null : Number(w.remaining_pct);
      const hasRem = rawRem !== null && Number.isFinite(rawRem);
      const rem = hasRem ? Math.max(0, Math.min(100, rawRem)) : null;
      const isUnlimited = w.detail === "无限";
      const tone = isUnlimited || !hasRem ? "ok" : rem <= 10 ? "danger" : rem < 30 ? "warn" : "ok";
      const remainText = w.detail ? esc(w.detail) : (hasRem ? `剩余 ${rem.toFixed(0)}%` : "剩余 —");
      const metaText = [hasRem && !isUnlimited ? `已用 ${(100 - rem).toFixed(0)}%` : "", w.reset_text ? esc(w.reset_text) : ""]
        .filter(Boolean).join(" · ");
      return `<div class="q-window ${tone}">
        <div class="q-row"><span class="q-label">${esc(w.label)}</span><span class="q-remain">${remainText}</span></div>
        <div class="q-bar"><i style="width:${hasRem ? rem : 0}%"></i></div>
        <div class="q-meta">${metaText}</div>
      </div>`;
    }).join("");
    const account = c.account ? `<span class="q-account">· ${esc(c.account)}</span>` : "";
    const kind = quotaStateKind(c);
    const technical = QUOTA_TECHNICAL_KINDS.has(kind);
    const noteText = c.note || "";
    const shortNote = kind === "none" ? "" : quotaShortNote(c, kind);
    const details = technical && noteText
      ? `<details class="q-note-more"><summary>查看技术细节</summary><pre>${esc(noteText)}</pre></details>`
      : "";
    const note = kind !== "none"
      ? (shortNote ? `<div class="q-note">${esc(shortNote)}</div>${details}` : "")
      : (noteText ? `<div class="q-note">${esc(noteText)}</div>` : "");
    const body = wins
      ? `<div class="q-windows">${wins}</div>${note}`
      : `<div class="q-empty-body">${esc(kind !== "none" ? shortNote : (noteText || "暂无数据"))}</div>${details}`;
    return `<div class="quota-card">
      <div class="q-head">
        <span class="q-logo ${meta.cls}">${esc(meta.mark)}</span>
        <div class="q-title">
          <span class="q-name">${esc(c.name)}</span>
          <span class="q-plan">${esc(c.plan || "")}${account}</span>
        </div>
        <span class="q-chip ${esc(status)}">${esc(c.status_text || "")}</span>
      </div>
      ${body}
      <div class="q-source">${esc(c.source || "")}</div>
    </div>`;
  }).join(""));
}

/* ---------- 报告 / 数据 / 关于 ---------- */
async function loadAppStatus(force = false) {
  if (!force && state.appStatus) return state.appStatus;
  state.appStatus = await inv("get_app_status");
  const sideVersion = $("#side-version");
  if (sideVersion && state.appStatus.version) sideVersion.textContent = "v" + state.appStatus.version;
  return state.appStatus;
}

function fmtBytes(n) {
  const num = finiteNumber(n);
  if (!num || num <= 0) return "0 B";
  if (num < 1024) return `${num} B`;
  if (num < 1024 * 1024) return `${(num / 1024).toFixed(1)} KB`;
  return `${(num / 1024 / 1024).toFixed(1)} MB`;
}

function reportStatusHtml(st) {
  // 任务 / 最近运行 / 最近报告三卡并排；窄窗（≤860px）纵向堆叠。
  const dateText = st.latest_report_date
    ? `${st.latest_report_date.slice(0, 4)}-${st.latest_report_date.slice(4, 6)}-${st.latest_report_date.slice(6, 8)}`
    : "";
  const fileName = st.latest_report ? st.latest_report.split(/[\\/]/).pop() : "";
  const taskDisabled = (IS_SERVE || IS_DEMO)
    ? ' disabled aria-disabled="true" title="计划任务请在桌面版设置" aria-label="计划任务请在桌面版设置"'
    : "";
  return `<div class="report-state-grid">
    <article class="report-state-card">
      <h3>自动任务</h3>
      <p class="report-state-value">${st.task_enabled ? "已开启" : "未开启"}</p>
      <p class="report-state-meta">每个交易日 16:10（工作日触发；非交易日自动跳过）</p>
      <button class="btn btn-ghost btn-sm" id="btn-toggle-task"${taskDisabled}>${st.task_enabled ? "关闭每日任务" : "开启每日任务"}</button>
    </article>
    <article class="report-state-card">
      <h3>最近一次运行</h3>
      <p class="report-state-value">${st.last_run ? "成功" : "暂无成功记录"}</p>
      ${st.last_error ? `<p class="settings-status err">${esc(st.last_error)}</p>` : `<p class="report-state-meta">没有新的失败记录。</p>`}
      <p class="report-state-meta">生成失败可直接重试；不会覆盖已生成的报告。</p>
    </article>
    <article class="report-state-card">
      <h3>最近成功报告</h3>
      <p class="report-state-value">${fileName ? esc(dateText || "日期未知") : "还没有报告"}</p>
      <p class="report-state-meta">历史报告 ${finiteNumber(st.report_count) ?? 0} 份 · 可在下方直接阅读</p>
      ${fileName ? `<button class="btn btn-quiet btn-sm" id="btn-view-latest" data-report-id="${esc(st.latest_report_date || "")}">查看最新报告</button>` : `<p class="report-state-meta">首次生成后会直接在下方打开。</p>`}
    </article>
  </div>
  ${st.latest_write_error ? `<div class="rs-note" style="color:var(--orange)">latest.md 快照更新失败：${esc(st.latest_write_error)}（按日期的报告已生成）</div>` : ""}`;
}

function reportPanelHtml() {
  return `
    <div id="report-status"><div class="settings-status">读取状态…</div></div>
    <div class="setting-actions" style="margin-top:16px">
      <button class="btn btn-primary btn-sm" id="btn-run-report">${icon("refresh")}立即生成</button>
    </div>
    <div class="settings-status" id="report-msg" role="status" aria-live="polite" aria-atomic="true"></div>`;
}

function reportReaderBodyHtml() {
  const rv = state.reportViewer;
  if (rv.listError && !rv.doc) {
    return `<div class="rs-card" role="alert"><strong>报告列表读取失败：</strong>${esc(rv.listError)}</div>`;
  }
  if (rv.listLoading && !rv.doc && !rv.list.length) {
    return `<div class="report-reader-empty" role="status"><span class="spinner on" aria-hidden="true"></span> 正在加载历史每日研判报告…</div>`;
  }
  if (!rv.list.length && !rv.doc) {
    return `<div class="report-reader-empty">还没有可查看的每日研判报告。<br>点击上方「生成深度研报」即可基于最近交易日快照生成首份私人投顾研报；周末或盘中也可以直接到右侧向私人投顾提问。</div>`;
  }
  if (rv.docLoading && (!rv.doc || rv.doc.id !== rv.selectedId)) {
    return `<div class="report-reader-empty" role="status"><span class="spinner on" aria-hidden="true"></span> 正在打开 ${esc(rv.selectedId ? `${rv.selectedId.slice(0, 4)}-${rv.selectedId.slice(4, 6)}-${rv.selectedId.slice(6, 8)}` : "最新")} 报告…</div>`;
  }
  if (rv.docError) {
    return `<div class="rs-card" role="alert"><strong>读取报告失败：</strong>${esc(rv.docError)}</div>`;
  }
  if (!rv.doc) {
    return `<div class="report-reader-empty">请选择上方日期查看报告内容。</div>`;
  }
  if (rv.viewMode === "raw") {
    return `<pre class="report-md-raw">${esc(rv.doc.content)}</pre>`;
  }
  const split = AM.splitDailyReportAnchor(rv.doc.content);
  if (rv.viewMode === "facts") {
    return `<article class="report-md" aria-label="客观底账正文">${RM.renderDailyReportMarkdown(split.factsMd || rv.doc.content)}</article>`;
  }
  // 默认深度研报视图：若该份报告含锚点则突出展示深度研报段（含元信息条），否则回退展示旧版客观底账并附引导。
  if (split.hasAdvisor) {
    const meta = split.meta || {};
    const pills = [
      meta.style_name ? `<span class="chip chip-info">${esc(meta.style_name)}</span>` : "",
      meta.engine_id ? `<span class="chip chip-muted">引擎 ${esc(meta.engine_id)}</span>` : "",
      meta.based_on_latest_trading_day ? `<span class="chip chip-warn">基于最近交易日 ${esc(meta.core_date || rv.doc.date)}</span>` : "",
      meta.degraded ? `<span class="chip chip-warn">已降级：${esc(meta.degraded_reason || "保留基础分析")}</span>` : "",
    ].filter(Boolean).join("");
    return `${pills ? `<div class="advisor-report-meta-strip">${pills}</div>` : ""}<article class="report-md advisor-report-article" aria-label="私人投顾深度研报正文">${RM.renderDailyReportMarkdown(split.advisorMd)}</article>`;
  }
  return `<div class="advisor-legacy-banner">该日期当前为纯客观底账报告；点击上方「生成深度研报」可在保留这份客观底账的前提下叠加私人投顾深度解读与盲区提示。</div><article class="report-md" aria-label="每日研判报告正文">${RM.renderDailyReportMarkdown(rv.doc.content)}</article>`;
}

function reportReaderCardHtml() {
  const rv = state.reportViewer;
  const mode = rv.viewMode === "raw" || rv.viewMode === "facts" ? rv.viewMode : "advisor";
  const exportLabel = IS_TAURI ? "导出文件…" : "下载 .md 文件";
  const folderAction = IS_TAURI
    ? `<button type="button" class="link-btn" id="btn-open-reports">打开内部存储目录</button>`
    : "";
  return `
    <section class="rs-card report-reader-card" aria-label="每日研判软件内阅读器">
      <div class="rs-card-head">
        <span class="rs-card-title">研报阅读</span>
        <span class="rs-card-sub" id="report-reader-sub">${rv.doc ? `${esc(rv.doc.date)} · ${fmtBytes(rv.doc.size_bytes)}` : "软件内直接查看，按需导出"}</span>
      </div>
      <div class="report-reader-bar" id="report-reader-controls" data-render-form>
        <select class="report-reader-select" id="report-history-select" aria-label="选择历史每日研判报告"></select>
        <span class="report-reader-meta" id="report-reader-meta"></span>
        <div class="report-reader-actions">
          <div class="report-reader-seg" role="group" aria-label="阅读模式">
            <button type="button" id="btn-report-mode-advisor" class="${mode === "advisor" ? "active" : ""}" aria-pressed="${mode === "advisor"}">深度研报</button>
            <button type="button" id="btn-report-mode-facts" class="${mode === "facts" ? "active" : ""}" aria-pressed="${mode === "facts"}">纯底账</button>
            <button type="button" id="btn-report-mode-raw" class="${mode === "raw" ? "active" : ""}" aria-pressed="${mode === "raw"}">原始 Markdown</button>
          </div>
          <button type="button" class="btn btn-sm" id="btn-ask-advisor-about-report">${icon("sparkle")}前往私人投顾追问</button>
          <button type="button" class="btn btn-quiet btn-sm" id="btn-copy-report">复制全文</button>
          <button type="button" class="btn btn-ghost btn-sm" id="btn-export-report">${icon("external")}${exportLabel}</button>
        </div>
      </div>
      <div class="settings-status" id="report-export-msg" role="status" aria-live="polite" aria-atomic="true"></div>
      <div class="report-reader-body" id="report-reader-body" data-render-readonly>${reportReaderBodyHtml()}</div>
      <div class="report-reader-foot">
        <span>报告默认保存在软件本地数据目录中供随时回看；仅在点击「${exportLabel}」时导出到外部位置。</span>
        ${folderAction}
      </div>
    </section>`;
}

function updateReportReaderControls() {
  if (currentPage !== "report") return;
  const rv = state.reportViewer;
  const sel = $("#report-history-select");
  if (sel) {
    if (!rv.list.length) {
      sel.innerHTML = `<option value="">暂无历史报告</option>`;
      sel.disabled = true;
    } else {
      sel.disabled = false;
      sel.innerHTML = rv.list
        .map((item) => `<option value="${esc(item.id)}"${item.id === rv.selectedId ? " selected" : ""}>${esc(item.date)}（${fmtBytes(item.size_bytes)}）</option>`)
        .join("");
    }
  }
  const meta = $("#report-reader-meta");
  if (meta) {
    meta.textContent = rv.doc && rv.doc.updated_at ? `更新于 ${rv.doc.updated_at}` : (rv.list.length ? `共 ${rv.list.length} 份历史报告` : "");
  }
  const sub = $("#report-reader-sub");
  if (sub) {
    sub.textContent = rv.doc ? `${rv.doc.date} · ${fmtBytes(rv.doc.size_bytes)}` : "软件内直接查看，按需导出";
  }
  const mode = rv.viewMode === "raw" || rv.viewMode === "facts" ? rv.viewMode : "advisor";
  const btnA = $("#btn-report-mode-advisor");
  const btnF = $("#btn-report-mode-facts");
  const btnRaw = $("#btn-report-mode-raw");
  if (btnA) { btnA.classList.toggle("active", mode === "advisor"); btnA.setAttribute("aria-pressed", String(mode === "advisor")); }
  if (btnF) { btnF.classList.toggle("active", mode === "facts"); btnF.setAttribute("aria-pressed", String(mode === "facts")); }
  if (btnRaw) { btnRaw.classList.toggle("active", mode === "raw"); btnRaw.setAttribute("aria-pressed", String(mode === "raw")); }
  const hasDoc = Boolean(rv.doc && rv.doc.content);
  const copyBtn = $("#btn-copy-report");
  const expBtn = $("#btn-export-report");
  if (copyBtn) copyBtn.setAttribute("aria-disabled", hasDoc ? "false" : "true");
  if (expBtn) expBtn.setAttribute("aria-disabled", hasDoc ? "false" : "true");
}

function updateReportReaderBody() {
  if (currentPage !== "report") return;
  updateReportReaderControls();
  const body = $("#report-reader-body");
  if (!body) return;
  writeReadOnlyHtml(body, reportReaderBodyHtml());
}

async function loadDailyReportDoc(id) {
  const rv = state.reportViewer;
  const seq = ++rv.docSeq;
  rv.selectedId = id || "";
  rv.docLoading = true;
  rv.docError = null;
  updateReportReaderBody();
  try {
    const doc = await inv("read_daily_report", id ? { id } : {});
    if (seq !== rv.docSeq) return;
    rv.doc = doc;
    rv.selectedId = doc && doc.id ? doc.id : rv.selectedId;
    rv.docError = null;
  } catch (e) {
    if (seq !== rv.docSeq) return;
    rv.doc = null;
    rv.docError = String(e);
  } finally {
    if (seq === rv.docSeq) {
      rv.docLoading = false;
      updateReportReaderBody();
    }
  }
}

async function loadDailyReportList(preferId = "") {
  const rv = state.reportViewer;
  const seq = ++rv.listSeq;
  rv.listLoading = true;
  rv.listError = null;
  updateReportReaderBody();
  try {
    const list = await inv("list_daily_reports");
    if (seq !== rv.listSeq) return;
    rv.list = Array.isArray(list) ? list : [];
    rv.listError = null;
    rv.listLoading = false;
    if (!rv.list.length) {
      rv.selectedId = "";
      rv.doc = null;
      rv.docError = null;
      updateReportReaderBody();
      return;
    }
    const want = preferId && rv.list.some((x) => x.id === preferId)
      ? preferId
      : (rv.selectedId && rv.list.some((x) => x.id === rv.selectedId) ? rv.selectedId : rv.list[0].id);
    await loadDailyReportDoc(want);
  } catch (e) {
    if (seq !== rv.listSeq) return;
    rv.listLoading = false;
    rv.listError = String(e);
    updateReportReaderBody();
  }
}

function downloadDailyReportInBrowser(doc) {
  const fileName = RM.dailyReportExportFileName(doc);
  const blob = new Blob([String(doc.content || "")], { type: "text/markdown;charset=utf-8" });
  const url = URL.createObjectURL(blob);
  const a = document.createElement("a");
  a.href = url;
  a.download = fileName;
  document.body.appendChild(a);
  a.click();
  a.remove();
  setTimeout(() => URL.revokeObjectURL(url), 1000);
  return fileName;
}

function wireReportPanel() {
  const statusBox = $("#report-status");
  const msg = $("#report-msg");
  const exportMsg = $("#report-export-msg");
  const setMsg = (text, cls = "settings-status") => {
    if (msg && msg.isConnected) {
      msg.textContent = text;
      msg.className = cls;
    }
  };
  const setExportMsg = (text, cls = "settings-status") => {
    if (exportMsg && exportMsg.isConnected) {
      exportMsg.textContent = text;
      exportMsg.className = cls;
    }
  };
  const bindStatusActions = () => {
    // 状态带内容每次刷新重建，按钮事件随内容重新绑定。
    let taskToggleBusy = false;
    $("#btn-toggle-task")?.addEventListener("click", async (ev) => {
      if (IS_SERVE) {
        setMsg("计划任务请在桌面版设置", "settings-status err");
        return;
      }
      const btn = ev.currentTarget;
      if (taskToggleBusy || btn?.getAttribute("aria-busy") === "true") return;
      taskToggleBusy = true;
      setBusyButton(btn, true);
      setMsg("正在更新计划任务…");
      try {
        const st = await loadAppStatus(true);
        // 面板已切走时不再触发系统级任务开关。
        if (!statusBox || !statusBox.isConnected) return;
        const text = await inv("set_daily_task", { enabled: !st.task_enabled });
        setMsg(text, "settings-status ok");
        await refresh();
      } catch (e) {
        setMsg("更新失败：" + e, "settings-status err");
      } finally {
        taskToggleBusy = false;
        if (btn && btn.isConnected) setBusyButton(btn, false);
      }
    });
    $("#btn-view-latest")?.addEventListener("click", async () => {
      const id = $("#btn-view-latest")?.dataset.reportId || "";
      await loadDailyReportList(id);
      $("#report-reader-body")?.scrollIntoView?.({ behavior: motionName === "reduced" ? "auto" : "smooth", block: "start" });
    });
  };
  const refresh = async () => {
    try {
      const st = await loadAppStatus(true);
      if (!statusBox || !statusBox.isConnected) return;
      statusBox.innerHTML = reportStatusHtml(st);
      bindStatusActions();
    } catch (e) {
      if (statusBox && statusBox.isConnected) {
        statusBox.innerHTML = `<div class="settings-status err">读取失败：${esc(e)}</div>`;
      }
    }
  };
  refresh();
  loadDailyReportList();
  $("#btn-run-report")?.addEventListener("click", async () => {
    const btn = $("#btn-run-report");
    if (!msg || !msg.isConnected) return;
    if (btn && (btn.disabled || btn.getAttribute("aria-disabled") === "true")) return;
    const originalLabel = btn ? btn.innerHTML : "";
    const hadFocus = !!btn && document.activeElement === btn;
    if (btn) {
      // 保持按钮可聚焦：aria-disabled + 守卫拦截重复提交，避免焦点掉到 body。
      btn.setAttribute("aria-disabled", "true");
      btn.setAttribute("aria-busy", "true");
      btn.textContent = "正在生成…";
    }
    setMsg("正在生成每日研判报告（约 5–15 秒）；完成后将直接在下方打开。", "settings-status");
    try {
      await inv("run_report_now");
      await refresh();
      const latestId = state.appStatus?.latest_report_date || "";
      await loadDailyReportList(latestId);
      setMsg("报告已生成并在下方打开；如需保存外部副本可点击「导出文件…」。", "settings-status ok");
    } catch (e) {
      setMsg(`生成失败：${e}。可直接再次点击「立即生成」重试；已有历史报告不受影响。`, "settings-status err");
    } finally {
      if (btn && btn.isConnected) {
        btn.removeAttribute("aria-disabled");
        btn.removeAttribute("aria-busy");
        btn.innerHTML = originalLabel;
        if (hadFocus && document.activeElement !== btn) btn.focus();
      }
    }
  });
  $("#report-history-select")?.addEventListener("change", (ev) => {
    const id = ev.target && ev.target.value ? String(ev.target.value) : "";
    if (!id || id === state.reportViewer.selectedId) return;
    setExportMsg("");
    loadDailyReportDoc(id);
  });
  $("#btn-report-mode-advisor")?.addEventListener("click", () => {
    if (state.reportViewer.viewMode === "advisor") return;
    state.reportViewer.viewMode = "advisor";
    updateReportReaderBody();
  });
  $("#btn-report-mode-facts")?.addEventListener("click", () => {
    if (state.reportViewer.viewMode === "facts") return;
    state.reportViewer.viewMode = "facts";
    updateReportReaderBody();
  });
  $("#btn-report-mode-raw")?.addEventListener("click", () => {
    if (state.reportViewer.viewMode === "raw") return;
    state.reportViewer.viewMode = "raw";
    updateReportReaderBody();
  });
  $("#btn-copy-report")?.addEventListener("click", async () => {
    const doc = state.reportViewer.doc;
    if (!doc || !doc.content) {
      setExportMsg("当前没有可复制的报告。", "settings-status");
      return;
    }
    try {
      await navigator.clipboard.writeText(doc.content);
      setExportMsg(`已复制 ${doc.date} 报告全文到剪贴板。`, "settings-status ok");
    } catch (e) {
      setExportMsg("剪贴板不可用，可切换「原始 Markdown」手动复制。", "settings-status err");
    }
  });
  $("#btn-export-report")?.addEventListener("click", async (ev) => {
    const doc = state.reportViewer.doc;
    if (!doc || !doc.content) {
      setExportMsg("当前没有可导出的报告。", "settings-status");
      return;
    }
    const btn = ev.currentTarget;
    if (btn && btn.getAttribute("aria-busy") === "true") return;
    if (!IS_TAURI) {
      try {
        const name = downloadDailyReportInBrowser(doc);
        setExportMsg(`已下载文件：${name}`, "settings-status ok");
      } catch (e) {
        setExportMsg(`下载失败：${e}`, "settings-status err");
      }
      return;
    }
    if (btn) setBusyButton(btn, true);
    setExportMsg("请选择导出保存位置…");
    try {
      const saved = await inv("export_daily_report", { id: doc.id });
      if (saved) setExportMsg(`已导出至：${saved}`, "settings-status ok");
      else setExportMsg("已取消导出。", "settings-status");
    } catch (e) {
      setExportMsg(`导出失败：${e}`, "settings-status err");
    } finally {
      if (btn && btn.isConnected) setBusyButton(btn, false);
    }
  });
  $("#btn-open-reports")?.addEventListener("click", () => inv("open_folder", { kind: "reports" }).catch((e) => {
    setExportMsg("打开目录失败：" + e, "settings-status err");
  }));
  $("#report-reader-body")?.addEventListener("click", (ev) => {
    const btn = ev.target && ev.target.closest ? ev.target.closest("[data-report-sec]") : null;
    if (!btn) return;
    const secId = btn.dataset.reportSec;
    if (!secId) return;
    const target = document.getElementById(secId);
    target?.scrollIntoView?.({ behavior: motionName === "reduced" ? "auto" : "smooth", block: "start" });
  });
}

function initAdvisorStreamOnce() {
  if (state.advisor.streamSubscribed) return;
  if (!window.ShisuiBridge || typeof window.ShisuiBridge.subscribeAdvisorStream !== "function") return;
  state.advisor.streamSubscribed = true;
  window.ShisuiBridge.subscribeAdvisorStream((ev) => {
    if (!ev || typeof ev !== "object") return;
    const adv = state.advisor;
    if (adv.reportStream && adv.reportStream.runId && ev.run_id === adv.reportStream.runId) {
      adv.reportStream = AM.reduceStreamState(adv.reportStream, ev);
      refreshAdvisorReportStreamSlot();
    }
    if (adv.chatStream && adv.chatStream.runId && ev.run_id === adv.chatStream.runId) {
      adv.chatStream = AM.reduceStreamState(adv.chatStream, ev);
      refreshAdvisorChatStreamSlot();
    }
    if (ev.run_id && String(ev.run_id).startsWith("install-")) {
      const rid = String(ev.run_id);
      const base = adv.installStream && adv.installStream.runId === rid
        ? adv.installStream
        : AM.createStreamState(rid);
      adv.installStream = AM.reduceStreamState(base, ev);
      refreshAdvisorInstallProgressSlot();
    }
  });
}

async function ensureAdvisorMetaLoaded(force = false) {
  const adv = state.advisor;
  if (adv.loaded && !force) return;
  if (adv.loading) return;
  adv.loading = true;
  try {
    const [config, styles, engines, sessions] = await Promise.all([
      inv("get_advisor_config"),
      inv("list_advisor_styles"),
      inv("list_advisor_engines"),
      inv("list_advisor_sessions", {}),
    ]);
    adv.config = config || null;
    adv.styles = Array.isArray(styles) ? styles : [];
    adv.engines = Array.isArray(engines) ? engines : [];
    adv.sessions = Array.isArray(sessions) ? sessions : [];
    if (!adv.selectedStyleId && config && config.default_style_id) {
      adv.selectedStyleId = config.default_style_id;
    }
    adv.loaded = true;
    if (adv.sessions.length && !adv.activeSessionId) {
      adv.activeSessionId = adv.sessions[0].id;
      try {
        const msgs = await inv("get_advisor_session_messages", { session_id: adv.activeSessionId });
        adv.messages = Array.isArray(msgs) ? msgs : [];
      } catch (e) {
        adv.messages = [];
      }
    }
  } catch (e) {
    // 保持容错，具体面板展示错误
  } finally {
    adv.loading = false;
  }
}

function activeAdvisorEngine() {
  const adv = state.advisor;
  const defId = adv.config && adv.config.default_engine_id ? adv.config.default_engine_id : "opencode";
  return (adv.engines || []).find((e) => e.id === defId) || (adv.engines || [])[0] || null;
}

function advisorStreamBannerHtml(stream) {
  if (!stream) return "";
  if (stream.error) {
    return `<div class="advisor-stream-bar err" role="alert">${esc(stream.error)}</div>`;
  }
  if (!stream.busy) return "";
  if (String(stream.runId || "").startsWith("install-")) {
    const pm = AM.formatInstallProgressModel(stream);
    const barCls = pm.indeterminate ? "update-bar indeterminate" : "update-bar";
    const fillStyle = pm.indeterminate ? "" : ` style="width:${pm.barWidth}%"`;
    return `<div class="update-progress-card advisor-install-card" role="status" aria-live="polite">
      <div class="update-progress-head">
        <span class="spinner on" aria-hidden="true"></span>
        <b>${esc(pm.label)}</b>
        <span class="update-percent">${esc(pm.percentText)}</span>
      </div>
      <div class="${barCls}" role="progressbar" aria-valuemin="0" aria-valuemax="100"${pm.indeterminate ? "" : ` aria-valuenow="${pm.barWidth}"`}><i${fillStyle}></i></div>
      <div class="update-steps">
        ${pm.steps.map((st, idx) => `<span class="${st.state === "done" ? "done" : st.state === "active" ? "active" : ""}">${st.state === "done" ? "✓ " : `${idx + 1}. `}${esc(st.label)}</span>`).join("")}
      </div>
      ${pm.detailText ? `<div class="advisor-install-meta num">${esc(pm.detailText)}</div>` : ""}
    </div>`;
  }
  const stage = stream.stageLabel || "正在调用本地投顾引擎…";
  const preview = stream.buffer
    ? `<div class="advisor-stream-preview">${esc(stream.buffer.slice(-320))}</div>`
    : "";
  return `<div class="advisor-stream-bar" role="status" aria-live="polite">
    <div class="advisor-stream-head"><span class="spinner on" aria-hidden="true"></span><span>${esc(stage)}</span></div>
    ${preview}
  </div>`;
}

function refreshAdvisorReportStreamSlot() {
  const slot = $("#advisor-report-stream");
  if (!slot) return;
  writeReadOnlyHtml(slot, advisorStreamBannerHtml(state.advisor.reportStream));
}

function refreshAdvisorChatStreamSlot() {
  const slot = $("#advisor-chat-stream");
  if (!slot) return;
  writeReadOnlyHtml(slot, advisorStreamBannerHtml(state.advisor.chatStream));
}

function refreshAdvisorInstallProgressSlot() {
  const slot = $("#advisor-install-progress");
  if (!slot) return;
  writeReadOnlyHtml(slot, advisorStreamBannerHtml(state.advisor.installStream));
}

function advisorEngineBarHtml() {
  const adv = state.advisor;
  const eng = activeAdvisorEngine();
  const badge = AM.engineBadgeModel(eng, { isDesktop: IS_TAURI });
  const styles = adv.styles.length
    ? adv.styles
    : [{ id: "lidaxiao-value", name: "李大霄书籍稳健价值风" }];
  const selectedStyle = adv.selectedStyleId || (adv.config && adv.config.default_style_id) || "lidaxiao-value";
  const busy = Boolean(adv.reportStream && adv.reportStream.busy);
  return `
    <div class="advisor-toolbar" id="advisor-report-bar" data-render-form>
      <div class="advisor-toolbar-left">
        <button type="button" class="advisor-engine-pill tone-${esc(badge.tone)}" id="btn-jump-advisor-settings" title="前往设置切换或安装 CLI 投顾引擎">
          <span class="advisor-engine-dot" aria-hidden="true"></span>
          <span>${esc(eng ? eng.name : "OpenCode CLI")}</span>
          <span class="advisor-engine-state">${esc(badge.stateLabel)}</span>
        </button>
        <label class="advisor-style-label">
          <span>顾问风格</span>
          <select id="advisor-style-select" class="report-reader-select" aria-label="选择投顾风格">
            ${styles.map((s) => `<option value="${esc(s.id)}"${s.id === selectedStyle ? " selected" : ""}>${esc(s.name)}</option>`).join("")}
          </select>
        </label>
      </div>
      <div class="advisor-toolbar-right">
        <button type="button" class="btn btn-primary btn-sm" id="btn-generate-advisor-report"${busyAttrs(busy)}>生成深度研报</button>
        <button type="button" class="btn btn-ghost btn-sm" id="btn-cancel-advisor-report"${busy ? "" : " hidden"}>取消</button>
        <button type="button" class="btn btn-quiet btn-sm" id="btn-run-report">${icon("refresh")}仅生成底账</button>
      </div>
    </div>
    <div id="advisor-report-stream" data-render-readonly>${advisorStreamBannerHtml(adv.reportStream)}</div>`;
}

function advisorChatMessagesHtml() {
  const adv = state.advisor;
  const ctxDate = adv.attachedReportDate || (state.reportViewer.doc && state.reportViewer.doc.date) || "";
  if (!adv.messages.length) {
    const prompts = AM.quickAskPrompts(adv.config && adv.config.profile, ctxDate);
    return `<div class="adv-welcome">
      <div class="adv-welcome-head">
        <h2>私人证券分析师已就位</h2>
        <p>独立投顾工作台：结合您配置的投资者画像、当前行情与脱敏持仓权重，随时追问今日盘面、组合集中度、估值锚与容易忽略的隐性盲区。所有回答仅作分析参考，不构成投资建议。</p>
      </div>
      <div class="adv-quick-grid" role="group" aria-label="快捷追问">
        ${prompts.map((p, idx) => `<button type="button" class="advisor-quick-chip" data-quick-ask="${idx}"><strong>${esc(p.label)}</strong><span>${esc(p.prompt)}</span></button>`).join("")}
      </div>
    </div>`;
  }
  return adv.messages
    .map((m) => AM.buildAdvisorMessageHtml(m, esc, (md) => RM.renderDailyReportMarkdown(md)))
    .join("");
}

function refreshAdvisorChatMessagesReadOnly() {
  const box = $("#advisor-chat-messages");
  if (!box) return;
  writeReadOnlyHtml(box, advisorChatMessagesHtml());
  const scroller = $("#adv-thread") || box;
  scroller.scrollTop = scroller.scrollHeight;
  wireAdvisorQuickAskButtons();
}

function wireAdvisorQuickAskButtons() {
  const adv = state.advisor;
  const ctxDate = adv.attachedReportDate || (state.reportViewer.doc && state.reportViewer.doc.date) || "";
  const quickList = AM.quickAskPrompts(adv.config && adv.config.profile, ctxDate);
  document.querySelectorAll("#tab-advisor [data-quick-ask]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const item = quickList[Number(btn.dataset.quickAsk)];
      if (item && typeof window.__shisuiSubmitAdvisorChat === "function") {
        window.__shisuiSubmitAdvisorChat(item.prompt);
      }
    });
  });
}

function wireReportAdvisorBar() {
  const adv = state.advisor;
  const setReportMsg = (text, cls = "settings-status") => {
    const el = $("#report-msg");
    if (el && el.isConnected) {
      el.textContent = text;
      el.className = cls;
    }
  };

  $("#btn-jump-advisor-settings")?.addEventListener("click", () => {
    navigate("settings", { section: "advisor" });
  });
  $("#advisor-style-select")?.addEventListener("change", (ev) => {
    adv.selectedStyleId = String(ev.target.value || "lidaxiao-value");
  });
  $("#btn-ask-advisor-about-report")?.addEventListener("click", () => {
    adv.attachedReportDate = (state.reportViewer.doc && state.reportViewer.doc.date) || "";
    navigate("advisor");
  });

  $("#btn-generate-advisor-report")?.addEventListener("click", async () => {
    const btn = $("#btn-generate-advisor-report");
    const cancelBtn = $("#btn-cancel-advisor-report");
    if (btn && btn.getAttribute("aria-disabled") === "true") return;
    const runId = `rep-ui-${Date.now()}`;
    adv.reportStream = AM.createStreamState(runId);
    adv.reportStream.stageLabel = "正在启动 AI 研判引擎生成深度研报…";
    if (btn) setBusyButton(btn, true);
    if (cancelBtn) cancelBtn.hidden = false;
    refreshAdvisorReportStreamSlot();
    setReportMsg("正在结合客观底账与您的画像生成深度研报…", "settings-status");
    try {
      const res = await inv("generate_advisor_daily_report", {
        date_id: null,
        engine_id: (adv.config && adv.config.default_engine_id) || "opencode",
        style_id: adv.selectedStyleId || (adv.config && adv.config.default_style_id) || "lidaxiao-value",
        run_id: runId,
      });
      adv.reportStream = AM.reduceStreamState(adv.reportStream, { kind: "done", run_id: runId, text: "" });
      refreshAdvisorReportStreamSlot();
      state.reportViewer.viewMode = "advisor";
      if (res && res.doc) {
        state.reportViewer.doc = res.doc;
        state.reportViewer.selectedId = res.doc.id;
      }
      await loadDailyReportList(res && res.doc ? res.doc.id : "");
      await ensureAdvisorMetaLoaded(true);
      setReportMsg("深度研报已生成并保留原始客观底账（可随时切换「纯底账」核对）。", "settings-status ok");
    } catch (e) {
      adv.reportStream = AM.reduceStreamState(adv.reportStream, { kind: "error", run_id: runId, message: String(e) });
      refreshAdvisorReportStreamSlot();
      setReportMsg(`生成失败：${e}`, "settings-status err");
    } finally {
      if (btn && btn.isConnected) setBusyButton(btn, false);
      if (cancelBtn && cancelBtn.isConnected) cancelBtn.hidden = true;
    }
  });

  $("#btn-cancel-advisor-report")?.addEventListener("click", () => {
    const rid = adv.reportStream && adv.reportStream.runId;
    if (rid) inv("cancel_advisor_run", { run_id: rid }).catch(() => {});
  });
}

function renderReportPage() {
  const pane = $("#tab-report");
  if (!pane) return;
  initAdvisorStreamOnce();
  const adv = state.advisor;
  const reportDescription = IS_DEMO
    ? "网页预览展示 AI 深度研报与客观底账阅读演示；多轮追问请前往侧边栏「私人投顾」工作台。"
    : IS_SERVE
      ? "本地服务模式支持 AI 生成深度研报与阅读导出；CLI 安装与定时任务请在桌面版设置，多轮追问请前往「私人投顾」。"
      : "以 AI 研判引擎结合客观底账生成每日研报并支持应用内阅读与按需导出；多轮追问请前往侧边栏「私人投顾」工作台。";
  pane.innerHTML = `
    ${pageHead("每日研判", { description: reportDescription })}
    <section class="rs-card advisor-hero-card">
      <div class="rs-card-head">
        <span class="rs-card-title">AI 研报生成与引擎</span>
        <span class="rs-card-sub">深度研报保留客观底账锚点 · 既有规则仅作参考</span>
      </div>
      ${advisorEngineBarHtml()}
      <div class="settings-status" id="report-msg" role="status" aria-live="polite" aria-atomic="true"></div>
      <details class="advisor-task-details">
        <summary>定时任务与收盘底账状态（每个交易日 16:10）</summary>
        <div id="report-status" style="margin-top:12px"><div class="settings-status">读取状态…</div></div>
      </details>
    </section>
    ${reportReaderCardHtml()}`;
  wireReportPanel();
  wireReportAdvisorBar();
  if (!adv.loaded) {
    ensureAdvisorMetaLoaded().then(() => {
      if (currentPage === "report") renderReportPage();
    });
  }
}

/* ---------- 独立工作台：私人投顾 ---------- */

function renderAdvisorPage() {
  const pane = $("#tab-advisor");
  if (!pane) return;
  initAdvisorStreamOnce();
  const adv = state.advisor;
  const eng = activeAdvisorEngine();
  const badge = AM.engineBadgeModel(eng, { isDesktop: IS_TAURI });
  const styles = adv.styles.length ? adv.styles : [{ id: "lidaxiao-value", name: "李大霄书籍稳健价值风" }];
  const selectedStyle = adv.selectedStyleId || (adv.config && adv.config.default_style_id) || "lidaxiao-value";
  const activeSession = adv.sessions.find((s) => s.id === adv.activeSessionId) || null;
  const ctxDate = adv.attachedReportDate || (activeSession && activeSession.report_date) || "";
  const busy = Boolean(adv.chatStream && adv.chatStream.busy);
  const shareAmt = Boolean(adv.config && adv.config.share_absolute_amounts);

  const sessionRowsHtml = adv.sessions.length
    ? adv.sessions.map((s) => {
        const active = s.id === adv.activeSessionId;
        return `<div class="adv-session-row${active ? " active" : ""}">
          <button type="button" class="adv-session-btn" data-adv-pick-session="${esc(s.id)}" aria-current="${active ? "true" : "false"}">
            <span class="adv-session-title">${esc(s.title)}</span>
            <span class="adv-session-meta">${esc(s.report_date || (s.updated_at || "").slice(0, 10) || "随时对话")}</span>
          </button>
          <button type="button" class="adv-session-del" data-adv-del-session="${esc(s.id)}" title="删除对话" aria-label="删除对话 ${esc(s.title)}">${icon("trash")}</button>
        </div>`;
      }).join("")
    : `<div class="adv-session-empty">暂无历史对话。<br>发送首条追问将自动创建持久化会话。</div>`;

  pane.innerHTML = `
    <div class="advisor-workbench">
      <aside class="adv-rail" aria-label="私人投顾对话会话">
        <div class="adv-rail-head">
          <h2>私人投顾</h2>
          <button type="button" class="btn btn-sm" id="btn-new-advisor-session">+ 新对话</button>
        </div>
        <div class="adv-session-list" id="advisor-session-list" data-render-readonly>${sessionRowsHtml}</div>
        <div class="adv-rail-foot" data-render-form>
          <button type="button" class="advisor-engine-pill tone-${esc(badge.tone)}" id="btn-adv-jump-settings" title="前往「设置 → 投顾引擎与画像」切换或安装 CLI 引擎">
            <span class="advisor-engine-dot" aria-hidden="true"></span>
            <span>${esc(advisorShortEngineName(eng || { id: "opencode", name: "OpenCode" }))}</span>
            <span class="advisor-engine-state">${esc(badge.stateLabel)}</span>
          </button>
          <label class="adv-rail-style">
            <span>顾问风格</span>
            <select id="advisor-workbench-style" class="report-reader-select" aria-label="选择私人投顾风格">
              ${styles.map((s) => `<option value="${esc(s.id)}"${s.id === selectedStyle ? " selected" : ""}>${esc(s.name)}</option>`).join("")}
            </select>
          </label>
          <div class="adv-rail-privacy">${shareAmt ? "已开启持仓金额共享（可在设置关闭）" : "默认隐私保护：仅传持仓权重与盈亏百分比，不传绝对金额"}</div>
        </div>
      </aside>

      <section class="adv-main" aria-label="私人投顾对话区">
        <header class="adv-main-head">
          <div class="adv-main-title-group">
            <h1>${esc(activeSession ? activeSession.title : "新对话")}</h1>
            ${IS_DEMO ? `<span class="page-badge">演示数据</span>` : ""}
            ${ctxDate ? `<span class="adv-context-chip">已关联研报 ${esc(ctxDate)}<button type="button" id="btn-adv-open-report">查看研报</button><button type="button" id="btn-adv-clear-report" aria-label="取消关联研报">×</button></span>` : ""}
          </div>
          <div class="adv-main-head-acts">
            <button type="button" class="btn btn-quiet btn-sm" id="btn-adv-head-settings">引擎与画像设置</button>
          </div>
        </header>

        <div class="adv-mobile-bar" data-render-form>
          <select id="advisor-session-select" class="report-reader-select" aria-label="切换投顾对话会话">
            <option value="">新对话（随时开聊）</option>
            ${adv.sessions.map((s) => `<option value="${esc(s.id)}"${s.id === adv.activeSessionId ? " selected" : ""}>${esc(s.title)}</option>`).join("")}
          </select>
          <button type="button" class="btn btn-sm" id="btn-mobile-new-session">新对话</button>
          <button type="button" class="btn btn-sm" id="btn-mobile-del-session"${adv.activeSessionId ? "" : ' aria-disabled="true"'}>删除</button>
        </div>

        <div class="adv-thread" id="adv-thread">
          <div class="adv-thread-inner">
            <div id="advisor-chat-messages" data-render-readonly>${advisorChatMessagesHtml()}</div>
            <div id="advisor-chat-stream" data-render-readonly>${advisorStreamBannerHtml(adv.chatStream)}</div>
          </div>
        </div>

        <div class="adv-composer-wrap">
          <form class="advisor-chat-form" id="advisor-chat-form" data-render-form>
            <textarea id="advisor-chat-input" rows="2" placeholder="向私人投顾提问（如：我这组合最容易忽略什么盲区？Enter 发送，Shift+Enter 换行）" aria-label="输入投顾追问"></textarea>
            <div class="advisor-chat-form-actions">
              <span class="settings-status" id="advisor-chat-msg" role="status" aria-live="polite"></span>
              <button type="button" class="btn btn-sm" id="btn-cancel-advisor-chat"${busy ? "" : " hidden"}>停止</button>
              <button type="submit" class="btn btn-primary btn-sm" id="btn-send-advisor-msg"${busyAttrs(busy)}>发送追问</button>
            </div>
          </form>
        </div>
      </section>
    </div>`;

  wireAdvisorPage();
  if (!adv.loaded) {
    ensureAdvisorMetaLoaded().then(() => {
      if (currentPage === "advisor") renderAdvisorPage();
    });
  }
}

function wireAdvisorPage() {
  const adv = state.advisor;
  const setChatMsg = (text, cls = "settings-status") => {
    const el = $("#advisor-chat-msg");
    if (el && el.isConnected) {
      el.textContent = text;
      el.className = cls;
    }
  };

  const openSettings = () => navigate("settings", { section: "advisor" });
  $("#btn-adv-jump-settings")?.addEventListener("click", openSettings);
  $("#btn-adv-head-settings")?.addEventListener("click", openSettings);
  $("#advisor-workbench-style")?.addEventListener("change", (ev) => {
    adv.selectedStyleId = String(ev.target.value || "lidaxiao-value");
  });
  $("#btn-adv-open-report")?.addEventListener("click", () => navigate("report"));
  $("#btn-adv-clear-report")?.addEventListener("click", () => {
    adv.attachedReportDate = "";
    renderAdvisorPage();
  });

  const startNewSession = () => {
    adv.activeSessionId = "";
    adv.messages = [];
    renderAdvisorPage();
    $("#advisor-chat-input")?.focus();
  };
  $("#btn-new-advisor-session")?.addEventListener("click", startNewSession);
  $("#btn-mobile-new-session")?.addEventListener("click", startNewSession);

  const pickSession = async (sid) => {
    adv.activeSessionId = sid;
    if (!sid) {
      adv.messages = [];
      renderAdvisorPage();
      return;
    }
    try {
      const msgs = await inv("get_advisor_session_messages", { session_id: sid });
      adv.messages = Array.isArray(msgs) ? msgs : [];
      if (currentPage === "advisor") renderAdvisorPage();
    } catch (e) {
      setChatMsg(`读取会话失败：${e}`, "settings-status err");
    }
  };

  document.querySelectorAll("[data-adv-pick-session]").forEach((btn) => {
    btn.addEventListener("click", () => pickSession(btn.dataset.advPickSession || ""));
  });
  $("#advisor-session-select")?.addEventListener("change", (ev) => {
    pickSession(String(ev.target.value || ""));
  });

  const deleteSession = async (sid) => {
    if (!sid) return;
    try {
      await inv("delete_advisor_session", { session_id: sid });
      if (adv.activeSessionId === sid) {
        adv.activeSessionId = "";
        adv.messages = [];
      }
      await ensureAdvisorMetaLoaded(true);
      if (currentPage === "advisor") renderAdvisorPage();
    } catch (e) {
      setChatMsg(`删除会话失败：${e}`, "settings-status err");
    }
  };
  document.querySelectorAll("[data-adv-del-session]").forEach((btn) => {
    btn.addEventListener("click", (ev) => {
      ev.stopPropagation();
      deleteSession(btn.dataset.advDelSession || "");
    });
  });
  $("#btn-mobile-del-session")?.addEventListener("click", () => {
    if (adv.activeSessionId) deleteSession(adv.activeSessionId);
  });

  const submitChat = async (rawText) => {
    const text = String(rawText || "").trim();
    if (!text) return;
    const sendBtn = $("#btn-send-advisor-msg");
    const cancelBtn = $("#btn-cancel-advisor-chat");
    const input = $("#advisor-chat-input");
    if (sendBtn && sendBtn.getAttribute("aria-disabled") === "true") return;
    const runId = `chat-ui-${Date.now()}`;
    adv.chatStream = AM.createStreamState(runId);
    adv.chatStream.stageLabel = "私人投顾正在结合你的画像与持仓分析…";
    if (sendBtn) setBusyButton(sendBtn, true);
    if (cancelBtn) cancelBtn.hidden = false;
    if (input) input.value = "";
    const prevMessages = adv.messages.slice();
    adv.messages = [...adv.messages, { role: "user", content: text, created_at: new Date().toISOString() }];
    refreshAdvisorChatMessagesReadOnly();
    refreshAdvisorChatStreamSlot();
    setChatMsg("");
    try {
      const res = await inv("send_advisor_message", {
        session_id: adv.activeSessionId || null,
        report_date: adv.attachedReportDate || null,
        engine_id: (adv.config && adv.config.default_engine_id) || "opencode",
        style_id: adv.selectedStyleId || (adv.config && adv.config.default_style_id) || "lidaxiao-value",
        content: text,
        run_id: runId,
      });
      adv.chatStream = AM.reduceStreamState(adv.chatStream, { kind: "done", run_id: runId, text: "" });
      refreshAdvisorChatStreamSlot();
      if (res && res.session) {
        adv.activeSessionId = res.session.id;
        const msgs = await inv("get_advisor_session_messages", { session_id: res.session.id });
        adv.messages = Array.isArray(msgs) ? msgs : adv.messages;
        const sessions = await inv("list_advisor_sessions", {});
        adv.sessions = Array.isArray(sessions) ? sessions : adv.sessions;
        if (currentPage === "advisor") renderAdvisorPage();
        return;
      }
      refreshAdvisorChatMessagesReadOnly();
    } catch (e) {
      adv.messages = prevMessages;
      refreshAdvisorChatMessagesReadOnly();
      if (input && input.isConnected && !input.value) input.value = text;
      adv.chatStream = AM.reduceStreamState(adv.chatStream, { kind: "error", run_id: runId, message: String(e) });
      refreshAdvisorChatStreamSlot();
      setChatMsg(`发送失败：${e}`, "settings-status err");
    } finally {
      if (sendBtn && sendBtn.isConnected) setBusyButton(sendBtn, false);
      if (cancelBtn && cancelBtn.isConnected) cancelBtn.hidden = true;
    }
  };

  window.__shisuiSubmitAdvisorChat = submitChat;

  $("#advisor-chat-form")?.addEventListener("submit", (ev) => {
    ev.preventDefault();
    const input = $("#advisor-chat-input");
    submitChat(input ? input.value : "");
  });
  $("#advisor-chat-input")?.addEventListener("keydown", (ev) => {
    if (ev.key === "Enter" && !ev.shiftKey) {
      ev.preventDefault();
      submitChat(ev.currentTarget.value);
    }
  });
  $("#btn-cancel-advisor-chat")?.addEventListener("click", () => {
    const rid = adv.chatStream && adv.chatStream.runId;
    if (rid) inv("cancel_advisor_run", { run_id: rid }).catch(() => {});
  });
  wireAdvisorQuickAskButtons();
}

/* ---------- 设置页：投顾引擎与画像（CC Switch 式工作台布局） ---------- */

function advisorShortEngineName(eng) {
  const id = String((eng && eng.id) || "");
  if (id === "opencode") return "OpenCode";
  if (id === "omp") return "OMP";
  if (id === "custom_cli") return "自定义 CLI";
  if (id === "builtin_api") return "内置 AI 接口";
  return (eng && eng.name) || id;
}

function advisorSourceLabel(kind) {
  if (kind === "managed") return "拾穗受管目录";
  if (kind === "system") return "本机系统 PATH";
  if (kind === "custom") return "自定义路径";
  if (kind === "builtin") return "内置 OpenAI 兼容接口";
  return "尚未安装";
}

function advisorSelectedEngine() {
  const adv = state.advisor;
  const engines = adv.engines || [];
  if (!engines.length) return null;
  const wanted = adv.selectedEngineId || (adv.config && adv.config.default_engine_id) || "opencode";
  return engines.find((e) => e.id === wanted) || engines[0];
}

function advisorEnginesWorkspaceHtml() {
  const adv = state.advisor;
  const engines = adv.engines || [];
  if (!engines.length) {
    return `<div class="cc-stage-empty"><span class="spinner on" aria-hidden="true"></span> 正在探测本机与受管 CLI 引擎…</div>`;
  }
  const cfg = adv.config || {};
  const eng = advisorSelectedEngine();
  const badge = AM.engineBadgeModel(eng, { isDesktop: IS_TAURI });
  const pref = (cfg.engines && cfg.engines[eng.id]) || {};
  const busy = adv.engineBusyId === eng.id;
  const riskNeeded = eng.requires_risk_confirm;
  const credMode = pref.credential_mode === "engine_native" ? "engine_native" : "shisui_profile";

  const switcherHtml = `
    <div class="cc-switcher-bar">
      <div class="cc-app-switcher" role="tablist" aria-label="选择要配置的投顾引擎">
        ${engines.map((item) => {
          const itemBadge = AM.engineBadgeModel(item, { isDesktop: IS_TAURI });
          const selected = item.id === eng.id;
          return `<button type="button" role="tab" class="cc-app-pill${selected ? " selected" : ""}${item.active ? " is-active" : ""}" data-select-engine="${esc(item.id)}" aria-selected="${selected}">
            <span class="cc-app-pill-top">
              <span class="advisor-engine-dot tone-${esc(itemBadge.tone)}" aria-hidden="true"></span>
              <span class="cc-app-pill-name">${esc(advisorShortEngineName(item))}</span>
              ${item.active ? `<span class="cc-active-dot-label">默认</span>` : (item.recommended ? `<span class="cc-rec-label">推荐</span>` : "")}
            </span>
            <span class="cc-app-pill-sub">${esc(item.version || itemBadge.stateLabel)}</span>
          </button>`;
        }).join("")}
      </div>
      <button type="button" class="btn btn-quiet btn-sm cc-probe-btn" id="btn-refresh-advisor-engines">${icon("refresh")}重新探测</button>
    </div>`;

  const lifecycleBtns = [];
  if (eng.supports_auto_install) {
    lifecycleBtns.push(`<button type="button" class="btn btn-primary btn-sm" data-eng-action="install" data-eng-id="${esc(eng.id)}"${busyAttrs(busy || !badge.canInstall)}>${eng.source_kind === "managed" ? "校验升级" : "一键校验安装"}</button>`);
    lifecycleBtns.push(`<button type="button" class="btn btn-ghost btn-sm" data-eng-action="check_update" data-eng-id="${esc(eng.id)}"${busyAttrs(busy)}>检查更新</button>`);
  }
  if (eng.id === "opencode" || eng.id === "omp") {
    lifecycleBtns.push(`<button type="button" class="btn btn-ghost btn-sm" data-eng-action="import_local" data-eng-id="${esc(eng.id)}"${busyAttrs(busy || !badge.canImport)}>离线导入包…</button>`);
  }
  if (eng.id === "opencode" && eng.install_state !== "not_installed") {
    lifecycleBtns.push(`<button type="button" class="btn btn-quiet btn-sm" data-eng-action="restart" data-eng-id="opencode"${busyAttrs(busy)}>重启常驻服务</button>`);
  }
  if (eng.source_kind === "managed") {
    lifecycleBtns.push(`<button type="button" class="btn btn-ghost btn-sm" data-eng-action="uninstall" data-eng-id="${esc(eng.id)}"${busyAttrs(busy || !badge.canUninstall)}>卸载受管包</button>`);
  }
  if (eng.id === "builtin_api") {
    lifecycleBtns.push(`<button type="button" class="btn btn-quiet btn-sm" id="btn-jump-ai-providers">前往「AI 模型与额度」配置档案</button>`);
  }

  return `
    ${switcherHtml}
    <div id="advisor-install-progress" data-render-readonly>${advisorStreamBannerHtml(adv.installStream)}</div>
    <div class="settings-status" id="advisor-engines-msg" role="status" aria-live="polite"></div>

    <section class="cc-engine-stage" data-engine-card="${esc(eng.id)}">
      <header class="cc-stage-head">
        <div class="cc-stage-title-group">
          <div class="cc-stage-title-row">
            <h3>${esc(eng.name)}</h3>
            <span class="chip chip-${esc(badge.tone)}">${esc(badge.stateLabel)}</span>
            ${eng.version ? `<span class="cc-stage-ver num">${esc(eng.version)}</span>` : ""}
          </div>
          <p class="cc-stage-desc">${esc(eng.notes)}</p>
        </div>
        <div class="cc-stage-switch">
          ${eng.active
            ? `<span class="cc-active-indicator"><span class="advisor-engine-dot tone-ok" aria-hidden="true"></span>当前默认引擎</span>`
            : `<button type="button" class="btn btn-primary btn-sm" data-eng-action="activate" data-eng-id="${esc(eng.id)}"${busyAttrs(busy)}>切换为默认引擎</button>`}
        </div>
      </header>

      ${lifecycleBtns.length || (!IS_TAURI && eng.id !== "builtin_api") ? `
      <div class="cc-lifecycle-bar">
        ${lifecycleBtns.length ? `<div class="cc-lifecycle-actions">${lifecycleBtns.join("")}</div>` : ""}
        ${!IS_TAURI && eng.id !== "builtin_api" ? `<span class="advisor-desktop-hint">${esc(badge.desktopOnlyInstallHint)}</span>` : ""}
      </div>` : ""}

      <div class="cc-config-rows" data-render-form>
        <div class="cc-config-row">
          <div class="cc-config-label">
            <strong>安装来源与路径</strong>
            <span>${esc(advisorSourceLabel(eng.source_kind))}</span>
          </div>
          <div class="cc-config-ctrl">
            ${eng.id === "custom_cli"
              ? `<div class="advisor-custom-row">
                  <input type="text" data-custom-cli-path value="${esc(pref.custom_path || "")}" placeholder="桌面版选择本地 CLI 可执行路径（如 dsh.exe）" readonly>
                  <button type="button" class="btn btn-ghost btn-sm" data-eng-action="pick_custom" data-eng-id="custom_cli"${badge.canPickCustom ? "" : ' aria-disabled="true"'}>选择文件…</button>
                </div>`
              : eng.binary_path
                ? `<code class="cc-path-code" title="${esc(eng.binary_path)}">${esc(eng.binary_path)}</code>`
                : `<span class="cc-muted-val">${eng.id === "builtin_api" ? "直接复用拾穗内置 HTTP 客户端，无需外部可执行文件" : "尚未安装，可点击上方「一键校验安装」或「离线导入包…」"}</span>`}
          </div>
        </div>

        ${eng.id !== "builtin_api" ? `
        <div class="cc-config-row">
          <div class="cc-config-label">
            <strong>模型凭据来源</strong>
            <span>切换 API Key 同步方式；不修改您本机全局 CLI 配置文件</span>
          </div>
          <div class="cc-config-ctrl">
            <div class="theme-choice segmented cc-cred-seg" role="group" aria-label="模型凭据来源">
              <button type="button" data-eng-cred-btn="shisui_profile" data-eng-id="${esc(eng.id)}" class="${credMode === "shisui_profile" ? "active" : ""}" aria-pressed="${credMode === "shisui_profile"}">同步拾穗档案</button>
              <button type="button" data-eng-cred-btn="engine_native" data-eng-id="${esc(eng.id)}" class="${credMode === "engine_native" ? "active" : ""}" aria-pressed="${credMode === "engine_native"}">复用 CLI 原生登录</button>
            </div>
          </div>
        </div>` : ""}

        ${eng.id === "opencode" ? `
        <div class="cc-config-row">
          <div class="cc-config-label">
            <strong>只读沙箱策略</strong>
            <span>Tier-1 强制隔离，启动时由环境变量注入</span>
          </div>
          <div class="cc-config-ctrl">
            <div class="cc-sandbox-tags">
              <span class="chip chip-ok">bash: deny</span>
              <span class="chip chip-ok">edit: deny</span>
              <span class="chip chip-ok">write: deny</span>
              <span class="chip chip-info">挂载 shisui-advisor 只读插件</span>
            </div>
          </div>
        </div>` : ""}

        ${riskNeeded ? `
        <div class="cc-config-row">
          <div class="cc-config-label">
            <strong>外部 CLI 风险确认</strong>
            <span>二级外部工具需在桌面端显式确认边界后才允许执行</span>
          </div>
          <div class="cc-config-ctrl">
            <label class="advisor-check-row">
              <input type="checkbox" data-eng-risk="${esc(eng.id)}"${pref.external_cli_risk_accepted ? " checked" : ""}${IS_TAURI ? "" : " disabled"}>
              <span>我理解该外部 CLI 的能力边界，确认仅在隔离会话目录内运行${IS_TAURI ? "" : "（请在桌面版确认）"}</span>
            </label>
          </div>
        </div>` : ""}

        ${eng.id === "custom_cli" ? `
        <div class="cc-config-row">
          <div class="cc-config-label">
            <strong>调用参数模板</strong>
            <span>支持 <code>{context_file}</code> 与 <code>{prompt_file}</code> 占位符</span>
          </div>
          <div class="cc-config-ctrl">
            <div class="advisor-custom-row">
              <input type="text" data-custom-cli-args value="${esc(pref.custom_args_template || "--profile headless {prompt_file}")}" placeholder="--profile headless {prompt_file}"${IS_TAURI ? "" : " readonly"}>
              <button type="button" class="btn btn-sm" data-eng-action="dsh_preset" data-eng-id="custom_cli"${IS_TAURI ? "" : ' aria-disabled="true"'}>填入 DSH 预设</button>
              <button type="button" class="btn btn-sm" data-eng-action="save_custom" data-eng-id="custom_cli"${IS_TAURI ? "" : ' aria-disabled="true"'}>保存模板</button>
            </div>
          </div>
        </div>` : ""}
      </div>
    </section>`;
}

function advisorProfileWorkspaceHtml(cfg) {
  const adv = state.advisor;
  const prof = cfg.profile || {};
  const expVal = prof.experience || prof.experience_level || "beginner";
  const riskVal = prof.risk_tolerance || "steady";
  const horizonVal = prof.horizon || "long";
  return `
    <section class="settings-card cc-profile-stage">
      <form id="advisor-profile-form" class="advisor-profile-form" data-render-form>
        <div class="settings-card-head">
          <div>
            <h3>投资者画像</h3>
            <p class="desc">用于让每日深度研报与私人投顾贴合您的投资经验、回撤容忍度与持有周期。</p>
          </div>
        </div>
        <div class="settings-grid">
          <label class="field">
            <span>投资经验层级</span>
            <select id="adv-exp">
              <option value="beginner"${expVal === "beginner" ? " selected" : ""}>投资新手（偏好大白话与术语翻译）</option>
              <option value="intermediate"${expVal === "intermediate" ? " selected" : ""}>进阶投资者（熟悉宽基与估值指标）</option>
              <option value="experienced"${expVal === "experienced" ? " selected" : ""}>资深投资者（偏重宏观与组合对冲）</option>
            </select>
          </label>
          <label class="field">
            <span>风险承受偏好</span>
            <select id="adv-risk">
              <option value="conservative"${riskVal === "conservative" ? " selected" : ""}>保守防御（极度厌恶回撤）</option>
              <option value="steady"${riskVal === "steady" ? " selected" : ""}>稳健价值（安全边际优先）</option>
              <option value="balanced"${riskVal === "balanced" ? " selected" : ""}>均衡配置（估值与防守并重）</option>
              <option value="aggressive"${riskVal === "aggressive" ? " selected" : ""}>积极进取（可承受较大波动）</option>
            </select>
          </label>
          <label class="field">
            <span>计划投资周期</span>
            <select id="adv-horizon">
              <option value="short"${horizonVal === "short" ? " selected" : ""}>短期（1 年以内）</option>
              <option value="medium"${horizonVal === "medium" ? " selected" : ""}>中期（1–3 年）</option>
              <option value="long"${horizonVal === "long" ? " selected" : ""}>长期（3 年以上余钱投资）</option>
            </select>
          </label>
          <label class="field">
            <span>默认顾问风格</span>
            <select id="adv-default-style">
              ${(adv.styles.length ? adv.styles : [{ id: "lidaxiao-value", name: "李大霄书籍稳健价值风" }]).map((s) => `<option value="${esc(s.id)}"${s.id === cfg.default_style_id ? " selected" : ""}>${esc(s.name)}</option>`).join("")}
            </select>
          </label>
        </div>
        <label class="field">
          <span>个人补充说明（可选）</span>
          <textarea id="adv-notes" rows="2" placeholder="例如：仅用 3 年以上闲钱定投，单次回撤超过 15% 会焦虑，希望多提醒组合隐性重叠。">${esc(prof.notes || "")}</textarea>
        </label>

        <div class="cc-privacy-section">
          <h4>隐私脱敏与自动化边界</h4>
          <div class="cc-toggle-list">
            <label class="cc-toggle-item">
              <input type="checkbox" id="adv-web-search"${cfg.allow_web_search ? " checked" : ""}>
              <span><strong>允许 CLI 引擎联网检索催化信息</strong><em>需本机代理可用；无网或检索失败时诚实注明，不编造消息。</em></span>
            </label>
            <label class="cc-toggle-item">
              <input type="checkbox" id="adv-share-amounts"${cfg.share_absolute_amounts ? " checked" : ""}>
              <span><strong>允许传递具体持仓份额与金额</strong><em>默认关闭：仅向 AI 提供持仓权重与盈亏百分比，保护真实资产规模隐私。</em></span>
            </label>
            <label class="cc-toggle-item">
              <input type="checkbox" id="adv-sched-advisor"${cfg.scheduled_task_use_advisor ? " checked" : ""}>
              <span><strong>每日 16:10 定时任务自动附加深度研报</strong><em>默认关闭；开启后若超时或失败将自动优雅降级，完好保留纯客观底账。</em></span>
            </label>
          </div>
        </div>

        <div class="setting-actions" style="margin-top:16px">
          <button type="submit" class="btn btn-primary btn-sm" id="btn-save-advisor-profile">保存画像与偏好</button>
          <span class="settings-status" id="advisor-profile-msg" role="status" aria-live="polite"></span>
        </div>
      </form>
    </section>`;
}

function advisorStylesWorkspaceHtml(cfg) {
  const adv = state.advisor;
  const styles = adv.styles || [];
  if (!styles.length) {
    return `<div class="cc-stage-empty"><span class="spinner on" aria-hidden="true"></span> 正在加载顾问风格库…</div>`;
  }
  const isNew = adv.selectedStyleKey === "__new__";
  const selected = isNew
    ? null
    : (styles.find((s) => s.id === adv.selectedStyleKey) || styles.find((s) => s.id === cfg.default_style_id) || styles[0]);
  const isDefault = selected && selected.id === cfg.default_style_id;

  const listHtml = `
    <div class="cc-style-rail">
      <button type="button" class="btn btn-sm cc-new-style-btn${isNew ? " active" : ""}" id="btn-new-advisor-style">+ 新建自定义风格</button>
      <div class="cc-style-list" role="listbox" aria-label="顾问风格列表">
        ${styles.map((s) => {
          const active = !isNew && selected && s.id === selected.id;
          return `<button type="button" role="option" class="cc-style-item${active ? " active" : ""}" data-select-style="${esc(s.id)}" aria-selected="${active}">
            <span class="cc-style-item-head">
              <strong>${esc(s.name)}</strong>
              <span class="chip ${s.builtin ? "chip-muted" : "chip-info"}">${s.builtin ? "内置" : "自定义"}</span>
            </span>
            <span class="cc-style-item-desc">${esc(s.description || "自定义投资顾问风格")}</span>
          </button>`;
        }).join("")}
      </div>
    </div>`;

  const detailHtml = selected && selected.builtin
    ? `<div class="cc-style-detail">
        <header class="cc-style-detail-head">
          <div>
            <h3>${esc(selected.name)}</h3>
            <p class="desc">${esc(selected.description)}</p>
          </div>
          <div class="cc-style-detail-acts">
            ${isDefault
              ? `<span class="cc-active-indicator"><span class="advisor-engine-dot tone-ok" aria-hidden="true"></span>当前默认风格</span>`
              : `<button type="button" class="btn btn-quiet btn-sm" data-style-set-default="${esc(selected.id)}">设为默认</button>`}
            <button type="button" class="btn btn-primary btn-sm" data-style-clone="${esc(selected.id)}">复制为自定义风格</button>
          </div>
        </header>
        <div class="cc-style-preview" data-render-readonly><pre class="cc-style-body-pre">${esc(selected.body || "")}</pre></div>
        <div class="settings-status" id="advisor-style-msg" role="status" aria-live="polite"></div>
      </div>`
    : `<form id="advisor-style-form" class="cc-style-detail" data-render-form>
        <header class="cc-style-detail-head">
          <div>
            <h3>${isNew ? "新建自定义风格" : `编辑自定义风格 · ${esc(selected ? selected.name : "")}`}</h3>
            <p class="desc">使用 Markdown 描述您希望私人投顾遵循的分析框架、语气、侧重点与必查盲区。</p>
          </div>
          ${!isNew && selected ? `<div class="cc-style-detail-acts">
            ${isDefault ? `<span class="cc-active-indicator"><span class="advisor-engine-dot tone-ok" aria-hidden="true"></span>当前默认</span>` : `<button type="button" class="btn btn-quiet btn-sm" data-style-set-default="${esc(selected.id)}">设为默认</button>`}
            <button type="button" class="btn btn-ghost btn-sm" data-style-delete="${esc(selected.id)}">删除风格</button>
          </div>` : ""}
        </header>
        <div class="settings-grid">
          <label class="field">
            <span>风格 ID（小写字母/数字/连字符）</span>
            <input type="text" id="adv-style-id" value="${esc(selected ? selected.id : "")}" placeholder="例如：my-dividend-focus"${!isNew && selected ? " readonly" : ""}>
          </label>
          <label class="field">
            <span>风格名称</span>
            <input type="text" id="adv-style-name" value="${esc(selected ? selected.name : "")}" placeholder="例如：红利现金流防守风">
          </label>
        </div>
        <label class="field" style="margin-top:10px">
          <span>一句话简介</span>
          <input type="text" id="adv-style-desc" value="${esc(selected ? selected.description : "")}" placeholder="说明适用场景与核心关注点">
        </label>
        <label class="field" style="margin-top:10px">
          <span>风格指令正文（Markdown）</span>
          <textarea id="adv-style-body" rows="7" placeholder="描述分析顺序、语气与必查盲区…">${esc(selected ? selected.body : "")}</textarea>
        </label>
        <div class="setting-actions" style="margin-top:12px">
          <button type="submit" class="btn btn-primary btn-sm" id="btn-save-advisor-style">保存自定义风格</button>
          <span class="settings-status" id="advisor-style-msg" role="status" aria-live="polite"></span>
        </div>
      </form>`;

  return `<section class="settings-card cc-style-master-detail">${listHtml}${detailHtml}</section>`;
}

function renderAdvisorSettingsPanel(panel) {
  initAdvisorStreamOnce();
  const adv = state.advisor;
  const cfg = adv.config || {
    default_engine_id: "opencode",
    default_style_id: "lidaxiao-value",
    share_absolute_amounts: false,
    allow_web_search: true,
    scheduled_task_use_advisor: false,
    profile: { experience: "beginner", risk_tolerance: "steady", horizon: "long", notes: "" },
    engines: {},
  };
  const tab = ["engines", "profile", "styles"].includes(adv.settingsTab) ? adv.settingsTab : "engines";
  const engineCount = (adv.engines || []).length || 4;
  const styleCount = (adv.styles || []).length || 4;

  panel.innerHTML = `
    ${settingsPageHead("投顾引擎与画像", "统一管理本地 CLI 投顾引擎、模型凭据同步、投资者画像隐私边界与顾问风格库。", "服务与数据")}
    <div class="cc-subtabs" role="tablist" aria-label="投顾设置工作区">
      <button type="button" role="tab" class="cc-subtab${tab === "engines" ? " active" : ""}" data-adv-tab="engines" aria-selected="${tab === "engines"}">CLI 引擎 <span class="cc-tab-count num">${engineCount}</span></button>
      <button type="button" role="tab" class="cc-subtab${tab === "profile" ? " active" : ""}" data-adv-tab="profile" aria-selected="${tab === "profile"}">投资者画像与隐私</button>
      <button type="button" role="tab" class="cc-subtab${tab === "styles" ? " active" : ""}" data-adv-tab="styles" aria-selected="${tab === "styles"}">顾问风格库 <span class="cc-tab-count num">${styleCount}</span></button>
    </div>
    <div id="advisor-engines-slot" class="cc-workspace-body">
      ${tab === "engines"
        ? advisorEnginesWorkspaceHtml()
        : tab === "profile"
          ? advisorProfileWorkspaceHtml(cfg)
          : advisorStylesWorkspaceHtml(cfg)}
    </div>`;

  wireAdvisorSettingsPanel(panel);
  if (!adv.loaded) {
    ensureAdvisorMetaLoaded().then(() => {
      if (currentPage === "settings" && state.settingsSection === "advisor") {
        renderAdvisorSettingsPanel(panel);
      }
    });
  }
}

function wireAdvisorSettingsPanel(panel) {
  const adv = state.advisor;
  const setEngMsg = (text, cls = "settings-status") => {
    const el = $("#advisor-engines-msg");
    if (el && el.isConnected) { el.textContent = text; el.className = cls; }
  };
  const setProfMsg = (text, cls = "settings-status") => {
    const el = $("#advisor-profile-msg");
    if (el && el.isConnected) { el.textContent = text; el.className = cls; }
  };
  const setStyleMsg = (text, cls = "settings-status") => {
    const el = $("#advisor-style-msg");
    if (el && el.isConnected) { el.textContent = text; el.className = cls; }
  };

  // 顶部三工作区页签切换 + 键盘方向键导航
  const tabBtns = [...panel.querySelectorAll("[data-adv-tab]")];
  tabBtns.forEach((btn, idx) => {
    btn.addEventListener("click", () => {
      const next = btn.dataset.advTab;
      if (next && next !== adv.settingsTab) {
        adv.settingsTab = next;
        renderAdvisorSettingsPanel(panel);
      }
    });
    btn.addEventListener("keydown", (ev) => {
      let targetIdx = -1;
      if (ev.key === "ArrowRight") targetIdx = (idx + 1) % tabBtns.length;
      else if (ev.key === "ArrowLeft") targetIdx = (idx - 1 + tabBtns.length) % tabBtns.length;
      else if (ev.key === "Home") targetIdx = 0;
      else if (ev.key === "End") targetIdx = tabBtns.length - 1;
      if (targetIdx >= 0) {
        ev.preventDefault();
        adv.settingsTab = tabBtns[targetIdx].dataset.advTab;
        renderAdvisorSettingsPanel(panel);
        panel.querySelector(`[data-adv-tab="${adv.settingsTab}"]`)?.focus();
      }
    });
  });

  // AppSwitcher 引擎切换
  panel.querySelectorAll("[data-select-engine]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const id = btn.dataset.selectEngine;
      if (id && id !== adv.selectedEngineId) {
        adv.selectedEngineId = id;
        renderAdvisorSettingsPanel(panel);
      }
    });
  });

  $("#btn-jump-ai-providers")?.addEventListener("click", () => {
    selectSettingsSection("ai");
  });

  const refreshEngines = async () => {
    try {
      const [cfg, engines] = await Promise.all([inv("get_advisor_config"), inv("list_advisor_engines")]);
      adv.config = cfg;
      adv.engines = Array.isArray(engines) ? engines : [];
      if (currentPage === "settings" && state.settingsSection === "advisor") {
        renderAdvisorSettingsPanel(panel);
      }
    } catch (e) {
      setEngMsg(`探测引擎失败：${e}`, "settings-status err");
    }
  };

  $("#btn-refresh-advisor-engines")?.addEventListener("click", refreshEngines);

  // 分段式凭据来源切换
  panel.querySelectorAll("[data-eng-cred-btn]").forEach((btn) => {
    btn.addEventListener("click", async () => {
      const mode = btn.dataset.engCredBtn;
      const id = btn.dataset.engId;
      const cfg = JSON.parse(JSON.stringify(adv.config || {}));
      cfg.engines = cfg.engines || {};
      cfg.engines[id] = Object.assign({}, cfg.engines[id], { credential_mode: mode });
      try {
        adv.config = await inv("save_advisor_config", { config: cfg });
        renderAdvisorSettingsPanel(panel);
        setEngMsg("凭据来源已保存。", "settings-status ok");
      } catch (e) {
        setEngMsg(`保存失败：${e}`, "settings-status err");
      }
    });
  });

  panel.querySelectorAll("[data-eng-risk]").forEach((chk) => {
    chk.addEventListener("change", async () => {
      const id = chk.dataset.engRisk;
      const cfg = JSON.parse(JSON.stringify(adv.config || {}));
      cfg.engines = cfg.engines || {};
      cfg.engines[id] = Object.assign({}, cfg.engines[id], { external_cli_risk_accepted: Boolean(chk.checked) });
      try {
        adv.config = await inv("save_advisor_config", { config: cfg });
        setEngMsg(chk.checked ? `已确认 ${id} 外部 CLI 风险边界。` : `已取消 ${id} 风险确认。`, "settings-status ok");
      } catch (e) {
        setEngMsg(`保存失败：${e}`, "settings-status err");
      }
    });
  });

  panel.querySelectorAll("[data-eng-action]").forEach((btn) => {
    btn.addEventListener("click", async () => {
      if (btn.getAttribute("aria-disabled") === "true") return;
      const action = btn.dataset.engAction;
      const id = btn.dataset.engId;
      if (action === "dsh_preset") {
        const inp = panel.querySelector("[data-custom-cli-args]");
        if (inp) inp.value = "--profile headless {prompt_file}";
        setEngMsg("已填入 DSH 无头参数预设，请点击「保存模板」落盘。", "settings-status");
        return;
      }
      if (action === "save_custom") {
        const argsInp = panel.querySelector("[data-custom-cli-args]");
        const cfg = JSON.parse(JSON.stringify(adv.config || {}));
        cfg.engines = cfg.engines || {};
        cfg.engines.custom_cli = Object.assign({}, cfg.engines.custom_cli, {
          custom_args_template: String((argsInp && argsInp.value) || "").trim() || null,
        });
        try {
          adv.config = await inv("save_advisor_config", { config: cfg });
          setEngMsg("自定义 CLI 参数模板已保存。", "settings-status ok");
        } catch (e) {
          setEngMsg(`保存失败：${e}`, "settings-status err");
        }
        return;
      }
      if (action === "activate") {
        const cfg = JSON.parse(JSON.stringify(adv.config || {}));
        cfg.default_engine_id = id;
        try {
          adv.config = await inv("save_advisor_config", { config: cfg });
          await refreshEngines();
          setEngMsg(`已将默认投顾引擎切换为 ${id}。`, "settings-status ok");
        } catch (e) {
          setEngMsg(`切换失败：${e}`, "settings-status err");
        }
        return;
      }
      adv.engineBusyId = id;
      setBusyButton(btn, true);
      try {
        if (action === "check_update") {
          setEngMsg(`正在查询 ${id} 最新官方 Release…`);
          const info = await inv("check_advisor_engine_update", { engine_id: id });
          setEngMsg(
            `${id} 最新版本：${info.latest_version || "未知"}（校验清单：${info.checksum_available ? "官方 SHA-256 可用" : "缺失"}）`,
            "settings-status ok"
          );
        } else if (action === "install") {
          const rid = `install-${id}`;
          adv.installStream = AM.reduceStreamState(AM.createStreamState(rid), {
            kind: "stage",
            run_id: rid,
            stage: "fetch_release",
            label: `正在连接 ${id} 官方发布源…`,
          });
          refreshAdvisorInstallProgressSlot();
          setEngMsg("");
          try {
            await inv("install_advisor_engine", { engine_id: id });
            adv.installStream = null;
            await refreshEngines();
            setEngMsg(`${id} 安装并自检完成。`, "settings-status ok");
          } catch (installErr) {
            adv.installStream = null;
            refreshAdvisorInstallProgressSlot();
            throw installErr;
          }
        } else if (action === "import_local") {
          const picked = await inv("pick_advisor_engine_file");
          if (!picked) {
            setEngMsg("已取消本地导入。", "settings-status");
          } else {
            const ok = window.confirm(`确认从以下可信本地包导入 ${id} 吗？\n${picked}`);
            if (ok) {
              await inv("import_advisor_engine_local", { engine_id: id, source_path: picked, user_confirmed: true });
              await refreshEngines();
              setEngMsg(`${id} 离线导入并自检完成。`, "settings-status ok");
            }
          }
        } else if (action === "pick_custom") {
          const picked = await inv("pick_advisor_engine_file");
          if (picked) {
            const cfg = JSON.parse(JSON.stringify(adv.config || {}));
            cfg.engines = cfg.engines || {};
            cfg.engines.custom_cli = Object.assign({}, cfg.engines.custom_cli, { custom_path: picked });
            adv.config = await inv("save_advisor_config", { config: cfg });
            await refreshEngines();
            setEngMsg(`已选择自定义 CLI 路径：${picked}`, "settings-status ok");
          }
        } else if (action === "restart") {
          await inv("restart_advisor_engine", { engine_id: id });
          await refreshEngines();
          setEngMsg(`${id} 常驻服务已重启。`, "settings-status ok");
        } else if (action === "uninstall") {
          const ok = window.confirm(`确认卸载拾穗受管目录中的 ${id} 吗？（不会影响系统 PATH 或您的个人数据）`);
          if (ok) {
            await inv("uninstall_advisor_engine", { engine_id: id });
            await refreshEngines();
            setEngMsg(`已卸载受管 ${id}。`, "settings-status ok");
          }
        }
      } catch (e) {
        setEngMsg(`操作失败：${e}`, "settings-status err");
      } finally {
        adv.engineBusyId = "";
        if (btn && btn.isConnected) setBusyButton(btn, false);
      }
    });
  });

  $("#advisor-profile-form")?.addEventListener("submit", async (ev) => {
    ev.preventDefault();
    const btn = $("#btn-save-advisor-profile");
    if (btn && btn.getAttribute("aria-disabled") === "true") return;
    setBusyButton(btn, true);
    const base = JSON.parse(JSON.stringify(adv.config || { engines: {} }));
    base.default_style_id = String($("#adv-default-style")?.value || "lidaxiao-value");
    base.allow_web_search = Boolean($("#adv-web-search")?.checked);
    base.share_absolute_amounts = Boolean($("#adv-share-amounts")?.checked);
    base.scheduled_task_use_advisor = Boolean($("#adv-sched-advisor")?.checked);
    base.profile = {
      experience: String($("#adv-exp")?.value || "beginner"),
      risk_tolerance: String($("#adv-risk")?.value || "steady"),
      horizon: String($("#adv-horizon")?.value || "long"),
      notes: String($("#adv-notes")?.value || "").trim(),
    };
    try {
      adv.config = await inv("save_advisor_config", { config: base });
      adv.selectedStyleId = adv.config.default_style_id;
      setProfMsg("投资者画像与隐私偏好已保存。", "settings-status ok");
    } catch (e) {
      setProfMsg(`保存失败：${e}`, "settings-status err");
    } finally {
      if (btn && btn.isConnected) setBusyButton(btn, false);
    }
  });

  // 风格库 Master-Detail 交互
  panel.querySelectorAll("[data-select-style]").forEach((btn) => {
    btn.addEventListener("click", () => {
      adv.selectedStyleKey = btn.dataset.selectStyle;
      renderAdvisorSettingsPanel(panel);
    });
  });
  $("#btn-new-advisor-style")?.addEventListener("click", () => {
    adv.selectedStyleKey = "__new__";
    renderAdvisorSettingsPanel(panel);
    $("#adv-style-id")?.focus();
  });
  panel.querySelectorAll("[data-style-clone]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const src = (adv.styles || []).find((x) => x.id === btn.dataset.styleClone);
      if (!src) return;
      adv.selectedStyleKey = "__new__";
      renderAdvisorSettingsPanel(panel);
      const idInp = $("#adv-style-id");
      const nameInp = $("#adv-style-name");
      const descInp = $("#adv-style-desc");
      const bodyInp = $("#adv-style-body");
      if (idInp) idInp.value = `${src.id}-custom`;
      if (nameInp) nameInp.value = `${src.name}（自定义）`;
      if (descInp) descInp.value = src.description || "";
      if (bodyInp) bodyInp.value = src.body || "";
      setStyleMsg("已复制内置风格作为模板，修改后点击保存即可。", "settings-status");
      bodyInp?.focus();
    });
  });
  panel.querySelectorAll("[data-style-set-default]").forEach((btn) => {
    btn.addEventListener("click", async () => {
      const sid = btn.dataset.styleSetDefault;
      const cfg = JSON.parse(JSON.stringify(adv.config || {}));
      cfg.default_style_id = sid;
      try {
        adv.config = await inv("save_advisor_config", { config: cfg });
        adv.selectedStyleId = sid;
        renderAdvisorSettingsPanel(panel);
        setStyleMsg("已设为默认顾问风格。", "settings-status ok");
      } catch (e) {
        setStyleMsg(`设置默认风格失败：${e}`, "settings-status err");
      }
    });
  });
  panel.querySelectorAll("[data-style-delete]").forEach((btn) => {
    btn.addEventListener("click", async () => {
      const sid = btn.dataset.styleDelete;
      try {
        await inv("delete_advisor_style", { id: sid });
        adv.styles = await inv("list_advisor_styles");
        adv.selectedStyleKey = "";
        renderAdvisorSettingsPanel(panel);
      } catch (e) {
        setStyleMsg(`删除失败：${e}`, "settings-status err");
      }
    });
  });
  $("#advisor-style-form")?.addEventListener("submit", async (ev) => {
    ev.preventDefault();
    const id = String($("#adv-style-id")?.value || "").trim();
    const name = String($("#adv-style-name")?.value || "").trim();
    const description = String($("#adv-style-desc")?.value || "").trim();
    const body = String($("#adv-style-body")?.value || "").trim();
    try {
      const saved = await inv("save_advisor_style", { id, name, description, body });
      adv.styles = await inv("list_advisor_styles");
      adv.selectedStyleKey = (saved && saved.id) || id;
      renderAdvisorSettingsPanel(panel);
      setStyleMsg(`已保存自定义风格 ${id}。`, "settings-status ok");
    } catch (e) {
      setStyleMsg(`保存风格失败：${e}`, "settings-status err");
    }
  });
}

/* ---------- 1.4.0c：ETF 决策罗盘 ----------
   只展示就绪矩阵、四问证据、缺口与报告状态；不展示策略结论、收益判断、
   目标价、买卖指令或系统仓位比例。四问只在选中指数时按需请求。 */

const COMPASS_LOG_KEY = "cm-compass-decision-log";
// index_code → { resp, fetchedOn }。按「抓取日」失效：fetchedOn 不是今天即过期并重新请求
//（不再比对 as_of——后端 as_of 是最新数据点日期，周末/发布前恒不是今天，会天天触发重取）。
const compassAssessmentCache = new Map();
// index_code → 进行中的请求：同一指数不重复发起（刷新撞上读取中时复用）。
const compassAssessmentInflight = new Map();
const COMPASS_PRICE_BASIS_LABELS = {
  unadjusted_price_only_no_dividends: "未复权价格、不含分红",
};

function compassPriceBasisLabel(value) {
  return COMPASS_PRICE_BASIS_LABELS[value] || value || "—";
}

function compassToday() {
  const d = new Date();
  return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
}

/** 四问缓存是否当天抓取；fetchedOn 缺失或不是今天一律视为过期（与 as_of 无关）。 */
function compassCacheEntryFresh(entry) {
  return !!entry && String(entry.fetchedOn ?? "") === compassToday();
}

/** 状态 chip：统一中性色，原 state id 放 title（映射见 RM.compassStateChip）。 */
function compassStateChipHtml(state) {
  const chip = RM.compassStateChip(state);
  return `<span class="chip ${chip.tone}" title="${esc(chip.id || "未知")}">${esc(chip.label)}</span>`;
}

function compassLogRead() {
  try {
    const raw = localStorage.getItem(COMPASS_LOG_KEY);
    return raw ? RM.compassDecisionLogView(JSON.parse(raw)) : null;
  } catch (e) {
    return null;
  }
}

function compassLogWrite(entry) {
  try {
    localStorage.setItem(COMPASS_LOG_KEY, JSON.stringify(entry));
    return true;
  } catch (e) {
    return false;
  }
}

function compassLogClear() {
  try { localStorage.removeItem(COMPASS_LOG_KEY); } catch (e) {}
}

function compassMissReason(missing, metric) {
  const item = (missing || []).find((m) => m.metric === metric);
  return item ? item.reasonLabel || "缺失" : "";
}

function compassKv(label, value, reason = "") {
  return `<div class="rs-kv"><span class="k">${esc(label)}</span><span class="v">${value}${reason ? ` <span class="cp-missing">${esc(reason)}</span>` : ""}</span></div>`;
}

function compassHealthHtml() {
  const m = state.market;
  const h = state.packHealth;
  const mode = m?.data_mode || h?.data_mode || "—";
  const view = RM.packStatusView(state.packStatus);
  const packText = IS_DEMO
    ? "网页演示"
    : view.valid
      ? "Pack 可用"
      : view.invalid
        ? "Pack 校验失败"
        : state.packStatusError
          ? "Pack 读取失败"
          : "Pack 未初始化";
  // 行情失败原因只在页级状态条出现一次，健康条不重复。
  return `<span class="cp-health-item">模式 ${esc(mode)}</span>
    <span class="cp-health-item">${esc(packText)}${h?.pack_as_of ? ` · as_of ${esc(h.pack_as_of)}` : ""}</span>
    <button type="button" class="btn btn-ghost btn-sm" data-nav="settings" data-section="data">数据与缓存</button>`;
}

function compassCompactCardHtml(card) {
  const c = state.compass;
  const s = card.selection;
  const rep = s.representative;
  const selected = c.selected === card.code;
  const loading = selected && c.assessmentLoading;
  return `<article class="cp-row${selected ? " selected" : ""}" id="cp-card-${esc(card.code)}">
    <div class="cp-row-main">
      <b id="cp-name-${esc(card.code)}">${esc(card.name)}</b>
      <span class="cp-code">${esc(card.code)}</span>
      <span class="cp-row-meta">${rep ? `${esc(rep.code)} ${esc(rep.name)}` : "代表 ETF 缺失"}</span>
    </div>
    <div class="cp-row-side">
      <span class="cp-row-meta">缺失 ${card.missingRows.length} · 不适用 ${card.naRows.length}</span>
      <button type="button" class="btn ${selected ? "btn-primary" : "btn-ghost"} btn-sm"
        data-compass-pick="${esc(card.code)}" id="cp-pick-${esc(card.code)}"
        aria-pressed="${selected ? "true" : "false"}"${loading ? ` aria-busy="true"` : ""}>
        ${loading ? "读取中…" : selected ? "已选" : "查看四问"}
      </button>
    </div>
    <details class="cp-details">
      <summary>证据与缺口</summary>
      <div class="cp-detail-body">
        <div class="rs-kv"><span class="k">规模 / 费率</span><span class="v">${rep && rep.scaleYi != null ? `${esc(RM.compassFixed(rep.scaleYi, 2))} 亿` : "—"} / ${rep && rep.feePct != null ? `${esc(RM.compassFixed(rep.feePct, 2))}%` : "—"}</span></div>
        <div class="rs-kv"><span class="k">核验 / 行情</span><span class="v">${esc(rep?.verifiedAt || "—")} · ${esc(card.quoteSymbol || "—")}</span></div>
        ${s.alternatives.map((a) => `<div class="rs-kv"><span class="k">${esc(a.code)} ${esc(a.name)}</span><span class="v">${a.scaleYi != null ? `${esc(RM.compassFixed(a.scaleYi, 2))} 亿` : "—"} · ${a.feePct != null ? `${esc(RM.compassFixed(a.feePct, 2))}%` : "—"}</span></div>`).join("")}
        ${card.missingRows.map((r) => `<div class="rs-kv"><span class="k">${esc(r.label)}</span><span class="v">${esc(RM.statusLabel(r.availability))}${r.reasonLabel ? ` · ${esc(r.reasonLabel)}` : ""}</span></div>`).join("")}
        ${card.naRows.map((r) => `<div class="rs-kv"><span class="k">${esc(r.label)}</span><span class="v">不适用${r.reasonLabel ? ` · ${esc(r.reasonLabel)}` : ""}</span></div>`).join("")}
        <div class="rs-note">许可未核对 ${card.unverifiedRows.length} 项${s.rankingRule ? ` · 代表选择规则：${esc(s.rankingRule)}` : ""}</div>
      </div>
    </details>
  </article>`;
}

function compassCardsHtml() {
  const c = state.compass;
  if (c.readinessLoading && !c.readiness) {
    return `<div class="cp-loading" role="status"><span class="spinner on" aria-hidden="true"></span> 正在读取就绪矩阵…</div>`;
  }
  if (c.readinessError && !c.readiness) {
    return `<div class="settings-status err">就绪矩阵读取失败：${esc(c.readinessError)}</div>
      <div class="setting-actions" style="margin-top:8px"><button type="button" class="btn btn-ghost btn-sm" data-compass-reload>重试</button></div>`;
  }
  if (!c.readiness) return "";
  const view = RM.compassReadinessView(c.readiness);
  return `<div class="cp-list">${view.indices.map(compassCompactCardHtml).join("")}</div>
    <div class="rs-note">证据核验 ${esc(view.evidenceCheckedAt || "—")} · 规模口径 ${esc(view.scaleAsOf || "—")} · ${esc(view.evidenceSource || "—")}；缺失/不适用不补 0。</div>
    <details class="cp-details">
      <summary>全局不可用指标（${view.unavailableMetrics.length} 项）· 矩阵缺口 ${view.gaps.length} 条 · 说明</summary>
      <div class="cp-detail-body">
        ${view.unavailableMetrics.map((m) => `<div class="rs-kv"><span class="k">${esc(m.label)}</span><span class="v">${esc(m.reasonLabel || "缺失")}</span></div>`).join("")}
        <div class="rs-note">${view.notes.map((n) => esc(n)).join(" ")}</div>
        <div class="rs-note">证据许可：${esc(view.evidenceLicense || "—")}</div>
        <div class="rs-note">指数代码核对：${esc(view.indexCodeVerification || "—")}</div>
      </div>
    </details>`;
}

function compassQuestionHtml(title, chipHtml, rowsHtml, detail) {
  return `<div class="cp-q">
    <div class="cp-q-head"><b>${esc(title)}</b>${chipHtml}</div>
    ${rowsHtml}
    <div class="rs-note cp-q-detail">${esc(detail || "")}</div>
  </div>`;
}

function compassAssessmentHtml() {
  const c = state.compass;
  if (!c.selected) {
    return `<div class="rs-card cp-empty"><b>选择指数查看四问</b><div class="rs-note">只在你选中的指数上请求真实证据，不会同时拉取六个指数。</div></div>`;
  }
  // 只有「没有可显示的结果」时才整块换成读取中/失败卡；同一指数重新读取时保留结果，只在头部标注。
  if (c.assessmentLoading && !c.assessment) {
    return `<div class="rs-card cp-loading" role="status"><span class="spinner on" aria-hidden="true"></span> 正在读取 ${esc(c.selected)} 四问证据…（联网抓取该指数、利率、两融与涨跌家数）</div>`;
  }
  if (c.assessmentError && !c.assessment) {
    return `<div class="rs-card">
      <div class="rs-card-head"><span class="rs-card-title">${esc(c.selected)} · 四问证据</span><span class="rs-card-sub">读取失败</span></div>
      <div class="settings-status err">${esc(c.assessmentError)}</div>
      <div class="setting-actions" style="margin-top:8px"><button type="button" class="btn btn-ghost btn-sm" data-compass-retry="${esc(c.selected)}">重试</button></div>
    </div>`;
  }
  if (!c.assessment) return "";
  const v = RM.compassAssessmentView(c.assessment);
  const val = v.valuation;
  const quality = v.quality;
  const trend = v.trend;
  const disc = v.discipline;
  const prod = v.product;

  const valuationRows = [
    compassKv("PE", val.pe != null ? esc(RM.compassFixed(val.pe, 2)) : "—", val.pe == null ? compassMissReason(val.missing, "index_pe") : ""),
    compassKv("PB", val.pb != null ? esc(RM.compassFixed(val.pb, 2)) : "—", val.pb == null ? compassMissReason(val.missing, "index_pb") : ""),
    compassKv("PB 分位", val.pbPercentile ? `${esc(RM.compassPct01(val.pbPercentile.pct))}（样本 ${val.pbPercentile.sample}）` : "—", val.pbPercentile ? "" : compassMissReason(val.missing, "index_pb_percentile")),
    compassKv("股息率", val.dividendYield != null ? `${esc(RM.compassFixed(val.dividendYield, 2))}%` : "—", val.dividendYield == null ? compassMissReason(val.missing, "index_dividend_yield") : ""),
    compassKv("ERP", val.erp != null ? esc(RM.compassFixed(val.erp, 2)) : "—", val.erp == null ? compassMissReason(val.missing, "index_erp") : ""),
    compassKv("股息率差", val.dySpread != null ? `${esc(RM.compassFixed(val.dySpread, 2))}%` : "—", val.dySpread == null ? compassMissReason(val.missing, "index_dy_spread") : ""),
    compassKv("PE 分位", val.pePercentile ? `${esc(RM.compassPct01(val.pePercentile.pct))}（样本 ${val.pePercentile.sample}）` : "—", val.pePercentile ? "" : compassMissReason(val.missing, "index_pe_percentile")),
    compassKv("价格分位", val.pricePercentile ? `${esc(RM.compassPct01(val.pricePercentile.pct))}（样本 ${val.pricePercentile.sample}；仅价格背景）` : "—", val.pricePercentile ? "" : compassMissReason(val.missing, "price_percentile")),
    compassKv("估值联合说明", esc(val.confirmationDetail || "—")),
  ].join("");

  // 质量/纪律/产品 chip 同样只陈述状态，不用颜色表示好坏。
  const qualityChip = compassStateChipHtml(quality.state);
  const qualityBaseRows = quality.items.length
    ? quality.items.map((item) => compassKv(item.label, esc(RM.compassFixed(item.value, 2)), item.asOf ? `截至 ${item.asOf}` : "")).join("")
    : ["index_weighted_roe", "index_earnings_growth", "index_payout_ratio"]
      .map((metric) => compassKv(RM.compassMetricLabel(metric), "—", compassMissReason(quality.missing, metric)))
      .join("");
  const qualityRows = qualityBaseRows + (quality.impliedRoeProxy
    ? compassKv("隐含 ROE (代理)", esc(RM.compassPct01(quality.impliedRoeProxy.value)), quality.impliedRoeProxy.note)
    : "");

  const ma200PosText = trend.ma200Position === "below"
    ? "收盘低于 MA200"
    : trend.ma200Position === "above"
      ? "收盘高于 MA200"
      : trend.ma200Position === "flat" || trend.ma200Position === "equal"
        ? "持平 MA200"
        : (trend.ma200 && Number.isFinite(trend.ma200.close) && Number.isFinite(trend.ma200.ma200))
          ? (trend.ma200.close > trend.ma200.ma200
            ? "收盘高于 MA200"
            : trend.ma200.close < trend.ma200.ma200
              ? "收盘低于 MA200"
              : "持平 MA200")
          : "—";
  const trendRows = [
    compassKv("角色定位", esc(trend.roleNote || "仅作背景观察，不参与估值定档")),
    trend.stagnationWarning ? compassKv("高位放量观测", esc(trend.stagnationWarning)) : "",
    compassKv(
      "收盘 / MA200",
      trend.ma200 ? `${esc(RM.compassFixed(trend.ma200.close, 2))} / ${esc(RM.compassFixed(trend.ma200.ma200, 2))}（${ma200PosText}，样本 ${trend.ma200.samples}）` : "—",
      trend.ma200 ? "" : compassMissReason(trend.missing, "ma200")
    ),
    compassKv("周线 MACD 柱", trend.macdWeekly ? `${esc(RM.compassFixed(trend.macdWeekly.hist, 4))}（${trend.macdWeekly.barsUsed} bar）` : "—", trend.macdWeekly ? "" : compassMissReason(trend.missing, "macd_weekly")),
    compassKv("月线 MACD 柱", trend.macdMonthly ? `${esc(RM.compassFixed(trend.macdMonthly.hist, 4))}（${trend.macdMonthly.barsUsed} bar）` : "—", trend.macdMonthly ? "" : compassMissReason(trend.missing, "macd_monthly")),
    compassKv("量能分位", trend.volume ? `${esc(RM.compassPct01(trend.volume.pct))}（${trend.volume.sample} 日，${esc(trend.volumeBucket || "—")}）` : "—", trend.volume ? "" : compassMissReason(trend.missing, "volume_percentile")),
  ].join("");

  const disciplineFields = [
    ["期限", disc.horizon],
    ["风险预算", disc.riskBudget],
    ["计划批次", disc.plannedBatches != null ? String(disc.plannedBatches) : null],
    ["触发条件", disc.triggers.length ? disc.triggers.join("；") : null],
    ["反事实", disc.counterfactual],
    ["复盘日期", disc.reviewDate],
  ];
  const disciplineRows = disciplineFields
    .map(([label, value]) => {
      const invalid = disc.invalidFields.includes(label === "期限" ? "horizon" : label === "风险预算" ? "risk_budget" : label === "计划批次" ? "planned_batches" : label === "触发条件" ? "triggers" : label === "反事实" ? "counterfactual" : "review_date");
      if (value) return compassKv(label, esc(value));
      return compassKv(label, "—", invalid ? "格式无效" : "未填写");
    })
    .join("");

  const productRows = [
    compassKv("ETF 费率", prod.etfFee != null ? `${esc(RM.compassFixed(prod.etfFee, 2))}%` : "—", prod.etfFee == null ? compassMissReason(prod.missing, "etf_fee") : ""),
    compassKv("ETF 规模", prod.etfScale != null ? `${esc(RM.compassFixed(prod.etfScale, 2))} 亿` : "—", prod.etfScale == null ? compassMissReason(prod.missing, "etf_scale") : ""),
    compassKv("20 日成交额", prod.etfLiquidity != null ? esc(RM.compassFixed(prod.etfLiquidity, 2)) : "—", prod.etfLiquidity == null ? compassMissReason(prod.missing, "etf_liquidity_20d") : ""),
    compassKv("折溢价", prod.etfPremium != null ? esc(RM.compassFixed(prod.etfPremium, 4)) : "—", prod.etfPremium == null ? compassMissReason(prod.missing, "etf_premium_discount") : ""),
    compassKv("跟踪误差", prod.etfTrackingError != null ? esc(RM.compassFixed(prod.etfTrackingError, 4)) : "—", prod.etfTrackingError == null ? compassMissReason(prod.missing, "etf_tracking_error") : ""),
  ].join("");

  const blockerChips = v.blockers.length
    ? v.blockers.map((b) => `<span class="chip chip-red" title="${esc(b.code)}">${esc(b.label)}</span>`).join(" ")
    : `<span class="chip chip-dim">无 blockers</span>`;
  const gapRows = v.gaps.length
    ? v.gaps.map((gap) => {
      const idx = gap.indexOf(":");
      const metric = idx > 0 ? gap.slice(0, idx) : gap;
      const reason = idx > 0 ? gap.slice(idx + 1) : "";
      return compassKv(RM.compassMetricLabel(metric), "—", RM.compassReasonLabel(reason));
    }).join("")
    : `<div class="rs-note">无缺口记录。</div>`;

  // 重新读取中 / 重新读取失败：结果保留，只在头部说明（失败时仍是上次 as_of 的数据）。
  const refreshNote = c.assessmentLoading
    ? `<span class="cp-refresh-note" role="status">正在重新读取…</span>`
    : c.assessmentError
      ? `<span class="cp-refresh-note err" role="status">重新读取失败：${esc(c.assessmentError)}；以下仍是 as_of ${esc(v.asOf)} 的数据。</span>`
      : "";
  const ctx = v.context || {};
  const ctxSummary = [
    ctx.marginPctFloat != null ? `两融占流通 ${esc(RM.compassFixed(ctx.marginPctFloat, 2))}%${ctx.marginLevel ? `（${esc(ctx.marginLevel)}）` : ""}` : "两融占比 —",
    ctx.ahPremium != null ? `AH 溢价 ${esc(RM.compassFixed(ctx.ahPremium, 2))}${ctx.ahPremiumPct != null ? `（5年分位 ${esc(RM.compassPct01(ctx.ahPremiumPct))}）` : ""}` : "AH 溢价 —",
    ctx.valuationScissors != null ? `估值剪刀差 ${esc(RM.compassFixed(ctx.valuationScissors, 2))}` : "估值剪刀差 —",
  ].join(" · ");
  return `<div class="rs-card cp-verdict" role="note">
      <b>当前策略结论未认证（conclusion_allowed=false）</b>
      <div class="rs-note">只展示四问证据、状态与缺口；不提供收益判断、目标价、买卖指令或系统仓位比例。</div>
    </div>
    <div class="rs-card" aria-label="四问证据">
      <div class="rs-card-head">
        <span class="rs-card-title cp-evidence-title" tabindex="-1">${esc(v.indexName || v.indexCode)} · 四问证据</span>
        <span class="rs-card-sub">${esc(v.ruleVersion)} · as_of ${esc(v.asOf)}${esc(RM.compassEvalSuffix(v.evalDate, v.asOf))} · 代表 ETF ${esc(v.representativeEtf || "—")}</span>
        <span class="spacer"></span>
        ${refreshNote}
        <button type="button" class="btn btn-ghost btn-sm" id="compass-assessment-reload" title="重新请求该指数的最新四问证据"${c.assessmentLoading ? ` aria-busy="true"` : ""}>重新读取</button>
        <button type="button" class="btn btn-quiet btn-sm cp-back-list" data-compass-back>返回指数列表</button>
      </div>
      <div class="cp-meta">价格口径：${esc(compassPriceBasisLabel(v.priceBasis))} · blockers ${v.blockers.length} 项 · gaps ${v.gaps.length} 项 · 宏观背景：${ctxSummary}</div>
      <div class="cp-q-grid">
        ${compassQuestionHtml("估值", compassStateChipHtml(val.state), valuationRows, val.detail)}
        ${compassQuestionHtml("质量", qualityChip, qualityRows, quality.detail)}
        ${compassQuestionHtml("趋势量能", compassStateChipHtml(trend.state), trendRows, trend.detail)}
        <div class="cp-q">
          <div class="cp-q-head"><b>纪律</b><span class="chip chip-dim" title="discipline_${esc(disc.status)}">${disc.status === "available" ? "已填写" : "缺失"}</span></div>
          ${disciplineRows}
          <div class="rs-note cp-q-detail">${esc(disc.detail)} <button type="button" class="btn btn-ghost btn-sm" data-compass-log-jump>前往决策日志</button></div>
        </div>
        ${compassQuestionHtml("ETF 产品证据", `<span class="chip chip-dim" title="product_${esc(prod.status)}">${esc(RM.statusLabel(prod.status))}</span>`, productRows, prod.detail)}
        <div class="cp-q">
          <div class="cp-q-head"><b>Blockers 与缺口</b><span class="chip chip-dim">${v.blockers.length + v.gaps.length} 项</span></div>
          <div class="cp-blockers">${blockerChips}</div>
          ${gapRows}
          <div class="rs-note cp-q-detail">结论未认证原因只在 blockers/gaps 中说明，不转化为买卖建议。</div>
        </div>
      </div>
    </div>`;
}

function compassWalkforwardHtml() {
  const c = state.compass;
  if (c.walkforwardLoading && !c.walkforward) {
    return `<div class="rs-card cp-loading" role="status"><span class="spinner on" aria-hidden="true"></span> 正在读取 walk-forward 报告摘要…</div>`;
  }
  if (c.walkforwardError && !c.walkforward) {
    return `<div class="rs-card"><div class="settings-status err">walk-forward 报告读取失败：${esc(c.walkforwardError)}</div>
      <div class="setting-actions" style="margin-top:8px"><button type="button" class="btn btn-ghost btn-sm" id="compass-wf-retry">重试</button></div></div>`;
  }
  if (!c.walkforward) return "";
  const w = RM.compassWalkforwardView(c.walkforward);
  const chipTone = w.status === "valid" ? "chip-teal" : w.status === "invalid" ? "chip-red" : "chip-dim";
  const statusText = w.status === "valid" ? "valid" : w.status === "invalid" ? "invalid" : "not_run";
  let body = "";
  if (w.status === "not_run") {
    body = `<div class="rs-note">尚未运行 walk-forward 报告；界面不会在这里启动网络回测。</div>
      <div class="cp-cli">shisui.exe --compass-walkforward --data-dir &lt;隔离数据目录&gt;</div>
      <div class="rs-note">${esc(w.detail)}${w.errorCode ? ` · ${esc(w.errorCode)}` : ""}</div>`;
  } else if (w.status === "invalid") {
    body = `<div class="settings-status err">报告无效：${esc(w.errorLabel || "未知原因")}（${esc(w.errorCode || "—")}）</div>
      <div class="rs-note">${esc(w.detail)} 原始报告内容不回显。</div>`;
  } else {
    const indexRows = w.indices.map((idx) => {
      const states = idx.states.length
        ? idx.states.map((st) => `<span class="chip chip-dim" title="${esc(st.state)}">${esc(st.label)} · ${st.samples != null ? `${st.samples} 例` : "—"}${st.status ? ` · ${esc(st.status)}` : ""}</span>`).join(" ")
        : `<span class="rs-note">无状态计数</span>`;
      const blockers = idx.blockers.length ? idx.blockers.map((b) => `<span class="chip chip-red" title="${esc(b)}">${esc(RM.compassReasonLabel(b))}</span>`).join(" ") : "";
      return `<details class="cp-details">
        <summary>${esc(idx.indexName || idx.indexCode)} ${esc(idx.indexCode)} · OOS ${idx.oosCount != null ? idx.oosCount : "—"} / 已定价 ${idx.pricedOos != null ? idx.pricedOos : "—"} · 状态 ${idx.states.length} 类</summary>
        <div class="cp-detail-body">
          ${compassKv("代表 ETF", esc(idx.representativeEtf || "—"))}
          ${compassKv("输入区间", idx.inputFirst || idx.inputLast ? `${esc(idx.inputFirst || "—")} → ${esc(idx.inputLast || "—")}` : "—")}
          ${compassKv("指数点位 / PE 样本", `${idx.points != null ? idx.points : "—"} / ${idx.pePoints != null ? idx.pePoints : "—"}`)}
          ${compassKv("样本外观测", `${idx.oosCount != null ? idx.oosCount : "—"}（已定价 ${idx.pricedOos != null ? idx.pricedOos : "—"}）`)}
          <div class="cp-blockers">${states} ${blockers}</div>
          ${idx.gaps.length ? `<div class="rs-note">缺口：${esc(idx.gaps.join("；"))}</div>` : ""}
        </div>
      </details>`;
    }).join("");
    body = `<div class="cp-meta">规则版本 ${esc(w.ruleVersion || "—")} · 生成 ${esc(w.generatedAt || "—")} · 价格口径 ${esc(compassPriceBasisLabel(w.priceBasis))} · 指数 ${w.indexCount} 个</div>
      ${indexRows || `<div class="rs-note">报告未包含指数摘要。</div>`}
      <div class="rs-note">只展示样本与状态计数；不展示收益均值/中位数/正收益比例作为建议，也不据此给出买卖指令。</div>`;
  }
  return `<div class="rs-card" aria-label="Walk-forward 报告">
    <div class="rs-card-head">
      <span class="rs-card-title">Walk-forward 报告</span>
      <span class="rs-card-sub"><span class="chip ${chipTone}">${esc(statusText)}</span>${w.errorCode ? ` ${esc(w.errorCode)}` : ""}</span>
      <span class="spacer"></span>
      <button type="button" class="btn btn-ghost btn-sm" id="compass-wf-reload">重新读取</button>
    </div>
    ${body}
  </div>`;
}

/** 日志卡状态：有草稿且与已保存日志不同 → 「未保存的修改」。 */
function compassLogDirty() {
  const c = state.compass;
  if (!c.logDraft) return false;
  const saved = c.log || RM.compassDecisionLogView({});
  return JSON.stringify(RM.compassLogSnapshot(c.logDraft)) !== JSON.stringify(RM.compassLogSnapshot(saved));
}

function localTodayYmd() {
  const now = new Date();
  const pad = (n) => String(n).padStart(2, "0");
  return `${now.getFullYear()}-${pad(now.getMonth() + 1)}-${pad(now.getDate())}`;
}

function compassReviewReminderNow() {
  const entry = state.compass.log || RM.compassDecisionLogView({});
  return RM.compassReviewReminder(entry, localTodayYmd());
}

function compassLogStatusText() {
  if (compassLogDirty()) return "未保存的修改";
  const entry = state.compass.log || RM.compassDecisionLogView({});
  if (entry.empty) return "未保存";
  const rem = compassReviewReminderNow();
  const base = `已保存${entry.savedAt ? ` · ${entry.savedAt}` : ""}`;
  return rem.due || rem.kind === "soon" ? `${base} · ${rem.short}` : base;
}

function compassReminderText(rem) {
  if (!rem || rem.kind === "none") return "";
  if (rem.due) return `${rem.label} — 仅提示按本人原定触发条件与反事实复核，不构成交易建议。`;
  if (rem.kind === "soon") return `${rem.label} — 届时可结合最新证据核对原定假设（仅本地提醒，不构成交易建议）。`;
  if (rem.kind === "invalid") return `${rem.label} — 请更正为有效日期（YYYY-MM-DD）。`;
  return `${rem.label}（本地提醒，不上传）。`;
}

/** 二级折叠区的状态 chip：walk-forward 三态/读取失败与日志保存状态。 */
function syncCompassSecondarySummary() {
  const c = state.compass;
  const wf = c.walkforward;
  const wfChip = $("#cp-wf-summary-chip");
  if (wfChip) {
    wfChip.textContent = c.walkforwardLoading
      ? "读取中…"
      : c.walkforwardError
        ? "读取失败"
        : !wf
          ? "未运行"
          : wf.status === "valid"
            ? "valid"
            : wf.status === "invalid"
              ? "invalid"
              : "未运行";
  }
  const logChip = $("#cp-log-summary-chip");
  if (logChip) logChip.textContent = compassLogStatusText();
}

function syncCompassLogStatus() {
  const node = $("#cp-log-status");
  if (node && node.isConnected) {
    node.textContent = compassLogStatusText();
    node.dataset.dirty = compassLogDirty() ? "true" : "false";
  }
  const remNode = $("#cp-log-reminder");
  if (remNode && remNode.isConnected) {
    const rem = compassReviewReminderNow();
    const text = compassReminderText(rem);
    remNode.hidden = !text;
    remNode.dataset.kind = rem.kind;
    remNode.textContent = text;
  }
  syncCompassSecondarySummary();
}

function compassLogHtml() {
  const c = state.compass;
  const saved = c.log || RM.compassDecisionLogView({});
  const rem = compassReviewReminderNow();
  const remText = compassReminderText(rem);
  // 有草稿先回填草稿（用户原样输入，含未通过校验的值）；否则显示已保存日志。
  const v = (name, fallback = "") => (c.logDraft ? c.logDraft[name] ?? "" : fallback);
  const invalid = (name) => (c.logInvalidField === name ? ` aria-invalid="true"` : "");
  return `<div class="rs-card" aria-label="决策日志">
    <div class="rs-card-head"><span class="rs-card-title">决策日志（本地）</span><span class="rs-card-sub" id="cp-log-status" data-dirty="${compassLogDirty() ? "true" : "false"}">${esc(compassLogStatusText())}</span></div>
    <div class="rs-note">由你逐项填写，保存在本机 localStorage；不自动填充、不上传、不写 APPDATA、不做同步。未保存的修改只留在本次会话。</div>
    <div id="cp-log-reminder" class="cp-log-reminder" data-kind="${esc(rem.kind)}" role="status"${remText ? "" : " hidden"}>${esc(remText)}</div>
    <form id="cp-log-form" class="cp-log-form" autocomplete="off">
      <label>期限<input name="horizon" value="${esc(v("horizon", saved.horizon))}" placeholder="如：3 年"${invalid("horizon")}></label>
      <label>风险预算<input name="riskBudget" value="${esc(v("riskBudget", saved.riskBudget))}" placeholder="如：单指数不超过总资产 10%"${invalid("riskBudget")}></label>
      <label>计划批次<input name="plannedBatches" type="number" min="1" step="1" value="${esc(v("plannedBatches", saved.plannedBatches != null ? String(saved.plannedBatches) : ""))}" placeholder="如：4" aria-describedby="cp-log-msg"${invalid("plannedBatches")}></label>
      <label>复盘日期<input name="reviewDate" type="date" value="${esc(v("reviewDate", saved.reviewDate))}"${invalid("reviewDate")}></label>
      <label class="cp-log-wide">触发条件<textarea name="triggers" rows="3" placeholder="逐条写下触发条件（天气/估值/趋势），不写系统仓位比例"${invalid("triggers")}>${esc(v("triggers", saved.triggers))}</textarea></label>
      <label class="cp-log-wide">反事实<textarea name="counterfactual" rows="3" placeholder="如果判断错误，如何退出或修正">${esc(v("counterfactual", saved.counterfactual))}</textarea></label>
    </form>
    <div class="setting-actions" style="margin-top:10px">
      <button type="button" class="btn btn-primary btn-sm" id="cp-log-save">保存到本机</button>
      <button type="button" class="btn btn-ghost btn-sm" id="cp-log-clear">清空</button>
      <button type="button" class="btn btn-ghost btn-sm" id="cp-log-export">导出 JSON</button>
    </div>
    <div class="${esc(c.logMsgTone || "settings-status")}" id="cp-log-msg" role="status" aria-live="polite">${esc(c.logMsg)}</div>
  </div>`;
}

function compassFormValues() {
  const form = $("#cp-log-form");
  const val = (name) => (form && form.elements[name] ? String(form.elements[name].value ?? "") : "");
  return {
    horizon: val("horizon"),
    riskBudget: val("riskBudget"),
    plannedBatches: val("plannedBatches"),
    triggers: val("triggers"),
    counterfactual: val("counterfactual"),
    reviewDate: val("reviewDate"),
  };
}

function setCompassLogMsg(text, cls = "settings-status") {
  state.compass.logMsg = text;
  state.compass.logMsgTone = cls;
  const node = $("#cp-log-msg");
  if (node && node.isConnected) {
    node.textContent = text;
    node.className = cls;
  }
}

/** 校验未过：记入 state（重建表单后 aria-invalid 仍在）、标出字段、聚焦并选中已填内容。 */
function flagCompassField(name, message) {
  state.compass.logInvalidField = name;
  const form = $("#cp-log-form");
  const field = form && form.elements[name];
  if (field) {
    field.setAttribute("aria-invalid", "true");
    field.focus();
    if (typeof field.select === "function") field.select();
  }
  setCompassLogMsg(message, "settings-status err");
}

function renderCompassAssessment() {
  const box = $("#compass-assessment");
  if (!box || !box.isConnected) return;
  const c = state.compass;
  if (!c.selected) c.refocusReload = false;
  else if (document.activeElement && document.activeElement.id === "compass-assessment-reload") c.refocusReload = true;
  box.innerHTML = compassAssessmentHtml();
  // 键盘触发「重新读取」后按钮被读取态替换：读取结束把焦点还给重建的按钮/重试键；
  // 期间用户已把焦点移到别处（别的卡片、表单）则不抢回。
  if (c.refocusReload) {
    const target = box.querySelector("#compass-assessment-reload, [data-compass-retry]");
    const active = document.activeElement;
    if (target) {
      if (active === document.body || box.contains(active)) target.focus({ preventScroll: true });
      c.refocusReload = false;
    }
  }
}

function syncCompassCardSelection() {
  const c = state.compass;
  document.querySelectorAll("[data-compass-pick]").forEach((btn) => {
    const active = btn.dataset.compassPick === c.selected;
    const loading = active && c.assessmentLoading;
    btn.setAttribute("aria-pressed", active ? "true" : "false");
    if (loading) btn.setAttribute("aria-busy", "true");
    else btn.removeAttribute("aria-busy");
    btn.classList.toggle("btn-primary", active);
    btn.classList.toggle("btn-ghost", !active);
    btn.textContent = loading ? "读取中…" : active ? "已选" : "查看四问";
    const card = btn.closest(".cp-card, .cp-row");
    if (card) card.classList.toggle("selected", active);
  });
}

/** 窄窗选中指数后把四问证据滚入视口，并把焦点放到可聚焦的标题上。 */
function focusCompassEvidence() {
  if (isWideEnough()) return;
  const target = $("#compass-assessment");
  if (!target) return;
  const active = document.activeElement;
  const pick = document.querySelector(`[data-compass-pick="${CSS.escape(state.compass.selected || "")}"]`);
  // 用户已把焦点移到别处（日志表单、重新读取按钮等）时不抢焦点，也不滚动。
  if (active !== document.body && active !== pick) return;
  target.scrollIntoView({ block: "start", behavior: "auto" });
  const heading = target.querySelector(".cp-evidence-title");
  if (heading) {
    heading.setAttribute("tabindex", "-1");
    heading.focus({ preventScroll: true });
    return;
  }
  // 首次读取时四问还没回来：标题稍后才出现，等它出现再补焦点；
  // 但用户若已把焦点移到别处（例如日志表单），就不抢焦点。
  if (target.dataset.cpFocusPending === "true") return;
  target.dataset.cpFocusPending = "true";
  const observer = new MutationObserver(() => {
    const title = target.querySelector(".cp-evidence-title");
    if (!title) return;
    observer.disconnect();
    clearTimeout(timer);
    delete target.dataset.cpFocusPending;
    const active = document.activeElement;
    const pick = document.querySelector(`[data-compass-pick="${CSS.escape(state.compass.selected || "")}"]`);
    if (active === document.body || active === pick) {
      title.setAttribute("tabindex", "-1");
      title.focus({ preventScroll: true });
    }
  });
  const timer = setTimeout(() => {
    observer.disconnect();
    delete target.dataset.cpFocusPending;
  }, 15000);
  observer.observe(target, { childList: true, subtree: true });
}

/** 返回指数列表：滚回列表并聚焦当前选中的「查看四问」按钮。 */
function returnToCompassList() {
  const list = $("#compass-cards");
  if (!list) return;
  list.scrollIntoView({ block: "start", behavior: "auto" });
  const pick = document.querySelector(`[data-compass-pick="${CSS.escape(state.compass.selected || "")}"]`);
  if (pick) pick.focus({ preventScroll: true });
}

async function selectCompassIndex(code, force = false, focusEvidence = false) {
  const c = state.compass;
  const sameIndex = c.selected === code;
  if (!force) {
    // 同一指数读取中：不重复请求。
    if (sameIndex && c.assessmentLoading) return;
    // 同一指数、结果就是今天抓的：直接命中，不再请求（as_of 不是今天也照样命中——那是数据日期）。
    if (sameIndex && c.assessment && c.assessmentFetchedOn === compassToday()) {
      renderCompassAssessment();
      // 从「返回指数列表」再点同一指数：缓存分支也要把焦点送回四问标题。
      if (focusEvidence) requestAnimationFrame(focusCompassEvidence);
      return;
    }
  }
  c.selected = code;
  // 请求代次：响应回来时只有代次仍匹配，才能写入当前选中的四问。
  const seq = ++c.assessmentSeq;
  const cached = force ? null : compassAssessmentCache.get(code);
  const usable = compassCacheEntryFresh(cached) ? cached : null;
  if (cached && !usable) compassAssessmentCache.delete(code);
  // 同一指数重新读取时保留正在显示的结果（失败也仍显示上次抓取的数据）；换指数才清空。
  c.assessment = usable ? usable.resp : (sameIndex ? c.assessment : null);
  c.assessmentFetchedOn = usable ? usable.fetchedOn : (sameIndex ? c.assessmentFetchedOn : "");
  c.assessmentError = null;
  c.assessmentLoading = !usable;
  syncCompassCardSelection();
  renderCompassAssessment();
  if (focusEvidence) requestAnimationFrame(focusCompassEvidence);
  if (usable) return;
  let task = compassAssessmentInflight.get(code);
  if (!task) {
    // Tauri 命令参数必须是 camelCase（indexCode）；--serve 的 dispatch 两种键名都接受。
    task = Promise.resolve().then(() => inv("get_compass_assessment", { indexCode: code }));
    compassAssessmentInflight.set(code, task);
    const done = () => { if (compassAssessmentInflight.get(code) === task) compassAssessmentInflight.delete(code); };
    task.then(done, done);
  }
  try {
    const resp = await task;
    const fetchedOn = compassToday();
    compassAssessmentCache.set(code, { resp, fetchedOn });
    if (seq !== c.assessmentSeq) return; // 过期响应：只进缓存，不覆盖当前选中
    c.assessment = resp;
    c.assessmentFetchedOn = fetchedOn;
  } catch (e) {
    if (seq !== c.assessmentSeq) return;
    c.assessmentError = String(e);
  } finally {
    if (seq === c.assessmentSeq) {
      c.assessmentLoading = false;
      renderCompassAssessment();
      syncCompassCardSelection();
    }
  }
}

async function loadCompassReadiness(force = false) {
  const c = state.compass;
  if (c.readinessLoading) return;
  if (c.readiness && !force) return;
  c.readinessLoading = true;
  c.readinessError = null;
  const box = $("#compass-cards");
  if (box && box.isConnected) box.innerHTML = compassCardsHtml();
  try {
    c.readiness = await inv("get_compass_readiness");
  } catch (e) {
    c.readiness = null;
    c.readinessError = String(e);
  } finally {
    c.readinessLoading = false;
    const box2 = $("#compass-cards");
    if (box2 && box2.isConnected) box2.innerHTML = compassCardsHtml();
  }
}

async function loadCompassWalkforward(force = false) {
  const c = state.compass;
  if (c.walkforwardLoading) return;
  if (c.walkforward && !force) return;
  c.walkforwardLoading = true;
  c.walkforwardError = null;
  try {
    c.walkforward = await inv("get_compass_walkforward_report");
  } catch (e) {
    c.walkforward = null;
    c.walkforwardError = String(e);
  } finally {
    c.walkforwardLoading = false;
    const box = $("#compass-walkforward");
    if (box && box.isConnected) box.innerHTML = compassWalkforwardHtml();
    syncCompassSecondarySummary();
  }
}

function renderCompassHealth() {
  const box = $("#compass-health");
  if (box && box.isConnected) box.innerHTML = compassHealthHtml();
  // 行情刷新/重试只局部更新罗盘；页级状态条必须一起刷新，否则错误或恢复后仍显示旧状态。
  const status = $("#compass-page-status");
  if (status && status.isConnected) status.innerHTML = pageStatusHtml(marketStatusModel());
}

/** 健康条局部更新：先重读 Pack 状态/健康再渲染；不重建页面，表单草稿与焦点不受影响。 */
async function refreshCompassHealth() {
  if (!IS_DEMO) {
    try { await refreshPackState(); } catch (e) {}
  }
  renderCompassHealth();
}

/** 顶栏「刷新」在罗盘页生效：刷新健康条并重新请求当前已选指数（force，绕过当日缓存）。 */
async function refreshCompassFromTopBar() {
  if (currentPage !== "compass" || !state.compass.selected) return;
  await Promise.all([refreshCompassHealth(), selectCompassIndex(state.compass.selected, true)]);
}

function renderCompass() {
  const pane = $("#tab-compass");
  if (!pane) return;
  const c = state.compass;
  if (!c.log) c.log = compassLogRead();
  // 日志折叠区的展开状态与表单焦点一起保留：否则整页重建会把正在编辑的表单藏起来。
  const logWrapOpen = !!$("#compass-log-wrap")?.open;
  // 整页重建前记下表单内的焦点与光标，重建后还原（输入本身由 logDraft 回填）。
  const active = document.activeElement;
  const inForm = !!(active && active.closest && active.closest("#cp-log-form") && active.name);
  const canSelect = inForm && (active.tagName === "TEXTAREA" || !/^(number|date)$/.test(active.type));
  const focusName = inForm ? active.name : "";
  const selection = canSelect ? [active.selectionStart, active.selectionEnd] : null;
  pane.innerHTML = `
    ${pageHead("罗盘", {
      badge: IS_DEMO ? "演示数据" : "",
      description: "ETF 决策罗盘：只读证据与四问状态。当前策略结论未认证，不展示策略结论、收益判断、目标价或买卖指令。",
    })}
    <div id="compass-page-status">${pageStatusHtml(marketStatusModel())}</div>
    <div class="cp-health-line" id="compass-health">${compassHealthHtml()}</div>
    <div class="cp-work">
      <section class="cp-index-panel" aria-label="指数就绪矩阵">
        <div class="rs-card-head">
          <span class="rs-card-title">六指数</span>
          <span class="rs-card-sub">代表 ETF 与证据缺口</span>
          <span class="spacer"></span>
          <button type="button" class="btn btn-ghost btn-sm" id="compass-reload">重新读取</button>
        </div>
        <div id="compass-cards">${compassCardsHtml()}</div>
      </section>
      <aside class="cp-evidence-panel" aria-label="当前四问证据">
        <section id="compass-assessment">${compassAssessmentHtml()}</section>
        <details class="cp-secondary" id="compass-walkforward-wrap">
          <summary>Walk-forward 报告 <span class="chip chip-dim" id="cp-wf-summary-chip">读取中…</span></summary>
          <div id="compass-walkforward">${compassWalkforwardHtml()}</div>
        </details>
        <details class="cp-secondary" id="compass-log-wrap">
          <summary>本地决策日志 <span class="chip chip-dim" id="cp-log-summary-chip">未保存</span></summary>
          <section id="compass-log">${compassLogHtml()}</section>
        </details>
        <details class="cp-secondary" id="compass-tech-wrap">
          <summary>技术指令说明 <span class="chip chip-dim" id="cp-tech-summary-chip">只读校准</span></summary>
          <div class="rs-card" id="compass-tech-note" aria-label="技术指令说明">
            <div class="rs-card-head">
              <span class="rs-card-title">只读技术指令与口径边界</span>
              <span class="chip chip-dim">conclusion_allowed=false</span>
            </div>
            <div class="rs-note">罗盘仅展示只读证据与缺口，当前策略结论未认证（<code>conclusion_allowed=false</code>）：只陈述估值、质量、趋势量能、纪律与产品事实，不提供买卖建议、目标价、收益判断或系统仓位比例。</div>
            <div class="cp-cli">shisui.exe --compass-walkforward --data-dir &lt;隔离数据目录&gt;</div>
            <div class="rs-note">以上只读命令行用于离线生成或核验 walk-forward 样本摘要；界面内不发起联网回测，也不改动持仓与交易记录。</div>
          </div>
        </details>
      </aside>
    </div>`;
  if (logWrapOpen) {
    const logWrap = $("#compass-log-wrap");
    if (logWrap) logWrap.open = true;
  }
  if (focusName) {
    const field = $("#cp-log-form")?.elements[focusName];
    if (field) {
      field.focus({ preventScroll: true });
      if (selection && typeof field.setSelectionRange === "function") {
        try { field.setSelectionRange(selection[0], selection[1]); } catch (e) {}
      }
    }
  }
  if (!c.readiness && !c.readinessLoading) loadCompassReadiness();
  if (!c.walkforward && !c.walkforwardLoading) loadCompassWalkforward();
  if (!IS_DEMO && !state.packStatus && !state.packStatusLoading) refreshCompassHealth();
  // 已选指数是过去某天抓的（跨天）：回到页面首次渲染时自动重取这一个指数；同日重渲染不请求。
  if (c.selected && c.assessment && !c.assessmentLoading && !c.assessmentError && c.assessmentFetchedOn !== compassToday()) {
    selectCompassIndex(c.selected, true);
  }
  syncCompassSecondarySummary();
}

// 罗盘按钮统一走文档级委托：卡片/评估区/报告区局部重渲染后无需重新绑定。
document.addEventListener("click", (e) => {
  if (e.target.closest("[data-compass-back]")) {
    e.preventDefault();
    returnToCompassList();
    return;
  }
  const pick = e.target.closest("[data-compass-pick]");
  if (pick) {
    e.preventDefault();
    // 只有用户点指数按钮才把焦点移到四问证据；重新读取/重试/顶栏刷新保持原焦点。
    selectCompassIndex(pick.dataset.compassPick, false, true);
    return;
  }
  const retry = e.target.closest("[data-compass-retry]");
  if (retry) {
    e.preventDefault();
    selectCompassIndex(retry.dataset.compassRetry, true);
    return;
  }
  if (e.target.closest("[data-compass-reload]")) {
    e.preventDefault();
    loadCompassReadiness(true);
    return;
  }
  if (e.target.closest("#compass-reload")) {
    e.preventDefault();
    loadCompassReadiness(true);
    return;
  }
  if (e.target.closest("#compass-wf-retry") || e.target.closest("#compass-wf-reload")) {
    e.preventDefault();
    loadCompassWalkforward(true);
    return;
  }
  if (e.target.closest("#compass-assessment-reload")) {
    e.preventDefault();
    // 读取中不重复触发（按钮保持可聚焦，焦点不因 disabled 掉到 body）。
    if (state.compass.assessmentLoading) return;
    if (state.compass.selected) selectCompassIndex(state.compass.selected, true);
    return;
  }
  if (e.target.closest("[data-compass-log-jump]")) {
    e.preventDefault();
    // 日志在二级折叠区里：先展开，否则隐藏的表单无法滚动或聚焦。
    const wrap = $("#compass-log-wrap");
    if (wrap) wrap.open = true;
    const form = $("#cp-log-form");
    if (form) {
      form.scrollIntoView({ block: "center" });
      const first = form.querySelector("input, textarea");
      if (first) first.focus({ preventScroll: true });
    }
    return;
  }
  if (e.target.closest("#cp-log-save")) {
    e.preventDefault();
    const values = compassFormValues();
    // 先校验再规范化：计划批次不是正整数就阻止保存，用户填的值留在输入框里。
    const batchesIssue = RM.compassPlannedBatchesIssue(values.plannedBatches);
    if (batchesIssue) {
      flagCompassField("plannedBatches", batchesIssue);
      return;
    }
    const view = RM.compassDecisionLogView(values);
    if (view.empty) {
      setCompassLogMsg("日志为空：请至少填写一项后再保存。", "settings-status err");
      return;
    }
    view.savedAt = new Date().toLocaleString("zh-CN", { hour12: false });
    if (!compassLogWrite(view)) {
      setCompassLogMsg("保存失败：浏览器本地存储不可用。", "settings-status err");
      return;
    }
    state.compass.log = view;
    state.compass.logDraft = null;
    state.compass.logInvalidField = "";
    syncCompassLogStatus();
    setCompassLogMsg("已保存到本机（localStorage）；不上传、不写 APPDATA。", "settings-status ok");
    return;
  }
  if (e.target.closest("#cp-log-clear")) {
    e.preventDefault();
    const dirty = compassLogDirty();
    if (!confirm(dirty
      ? "清空决策日志？将删除本机已保存的日志，并丢弃当前未保存的修改。"
      : "清空本机决策日志？只删除 localStorage 中的决策日志，不影响持仓与其他设置。")) return;
    compassLogClear();
    state.compass.log = RM.compassDecisionLogView({});
    state.compass.logDraft = null;
    state.compass.logInvalidField = "";
    const form = $("#cp-log-form");
    if (form) {
      form.querySelectorAll("input, textarea").forEach((input) => {
        input.value = "";
        input.removeAttribute("aria-invalid");
      });
    }
    syncCompassLogStatus();
    setCompassLogMsg("已清空本机决策日志。", "settings-status ok");
    return;
  }
  if (e.target.closest("#cp-log-export")) {
    e.preventDefault();
    const entry = state.compass.log;
    if (!entry || entry.empty) {
      setCompassLogMsg("没有已保存的日志可导出。", "settings-status err");
      return;
    }
    const blob = new Blob([JSON.stringify(entry, null, 2)], { type: "application/json" });
    const url = URL.createObjectURL(blob);
    const anchor = document.createElement("a");
    anchor.href = url;
    anchor.download = "shisui-compass-decision-log.json";
    document.body.appendChild(anchor);
    anchor.click();
    anchor.remove();
    setTimeout(() => URL.revokeObjectURL(url), 1500);
    // 导出的是已保存日志；未保存的修改不在文件里，明说以免误以为已带走。
    setCompassLogMsg(compassLogDirty()
      ? "已导出已保存的日志；当前未保存的修改不在文件里，需先保存再导出。"
      : "已导出本地 JSON 文件。", "settings-status ok");
  }
});

// 决策日志草稿：input 事件即记入会话内 state，整页重建（主题切换/页面往返）时回填。
document.addEventListener("input", (e) => {
  const field = e.target.closest ? e.target.closest("#cp-log-form [name]") : null;
  if (!field) return;
  state.compass.logDraft = compassFormValues();
  // 改成合法值即清掉该字段的错误标记；若提示仍是这条校验错误，一并清掉，不残留过期提示。
  if (field.name === state.compass.logInvalidField && !RM.compassPlannedBatchesIssue(field.value)) {
    state.compass.logInvalidField = "";
    field.removeAttribute("aria-invalid");
    if (state.compass.logMsg === "计划批次需为正整数") setCompassLogMsg("", "settings-status");
  }
  syncCompassLogStatus();
});

/** P1.7b：本地 Pack 状态区（设置 → 数据与缓存）。demo 不调用桌面命令。 */
function packStatusHtml(status, error = "") {
  if (IS_DEMO) {
    return `<div class="report-status">
      <div class="rs-kv"><span class="k">状态</span><span class="v">网页预览不读写本机 Pack</span></div>
      <div class="rs-kv"><span class="k">说明</span><span class="v">请在桌面版使用</span></div>
    </div>`;
  }
  const view = RM.packStatusView(status);
  const rows = [
    `<div class="rs-kv"><span class="k">状态</span><span class="v">${esc(view.headline)}</span></div>`,
  ];
  if (view.valid) {
    rows.push(...view.fields.map((field) => `<div class="rs-kv"><span class="k">${esc(field.label)}</span><span class="v">${esc(field.value)}</span></div>`));
  }
  if (view.error) {
    rows.push(`<div class="settings-status${view.tone === "err" ? " err" : ""}">${esc(view.error)}</div>`);
  } else if (error) {
    rows.push(`<div class="settings-status err">${esc(error)}</div>`);
  }
  if (view.gaps.length) {
    rows.push(`<div class="rs-note">缺口：${esc(view.gaps.join("；"))}</div>`);
  }
  return `<div class="report-status">${rows.join("")}</div>`;
}

/** P1.7b：数据健康（data_mode + 逐来源 origin/status/reason + gaps）。 */
function packHealthHtml(health, error = "") {
  if (IS_DEMO) {
    return `<div class="report-status">
      <div class="rs-kv"><span class="k">数据模式</span><span class="v">—（网页预览）</span></div>
      <div class="rs-kv"><span class="k">说明</span><span class="v">网页预览不读取本机数据健康</span></div>
    </div>`;
  }
  if (!health) {
    return `<div class="report-status">
      <div class="rs-kv"><span class="k">数据模式</span><span class="v">—</span></div>
      ${error ? `<div class="settings-status err">${esc(error)}</div>` : ""}
    </div>`;
  }
  const view = RM.packHealthView(health);
  const available = view.sources.filter((s) => s.status === "available").length;
  const conflictNote = view.conflicts
    ? (view.conflicts.ledgerError ? " · 冲突台账异常" : (view.conflicts.count > 0 ? ` · 冲突 ${view.conflicts.count} 条` : " · 无冲突"))
    : "";
  const failNote = view.qualityFailures.length ? ` · 质量告警 ${view.qualityFailures.length} 项` : "";
  const summary = `${view.modeLabel} · 来源 ${view.sources.length} 项（可用 ${available}）${view.gaps.length ? ` · 缺口 ${view.gaps.length} 项` : ""}${conflictNote}${failNote}${view.packId ? ` · Pack ${view.packId}${view.packAsOf ? `（as_of ${view.packAsOf}）` : ""}` : ""}`;
  const dbRowsHtml = view.dbDatasets.length
    ? `<div class="report-status">${view.dbDatasets.map((d) => `<div class="rs-kv"><span class="k">${esc(d.label || d.dataset)}</span><span class="v">主源 ${esc(d.activeSource)} · 本地库 ${esc(d.latestDate || "暂无")} · ${d.degraded ? "已降级" : "正常"}${d.circuitOpen ? "（熔断冷却）" : ""}</span></div>`).join("")}</div>`
    : "";
  const rawHtml = view.rawArchive
    ? `<div class="rs-kv"><span class="k">Raw 原始归档</span><span class="v">${view.rawArchive.exists ? `完整 ${view.rawArchive.filePairs} 对 · ${fmtBytes(view.rawArchive.totalBytes)} · ${view.rawArchive.sourcesCount} 源 / ${view.rawArchive.datasetsCount} 集${view.rawArchive.latestDate ? ` · 最新 ${esc(view.rawArchive.latestDate)}` : ""}${view.rawArchive.orphanBins + view.rawArchive.orphanMetas > 0 ? ` · 孤儿 ${view.rawArchive.orphanBins + view.rawArchive.orphanMetas}` : ""}` : "尚未生成"}</span></div>`
    : "";
  const conflictHtml = view.conflicts
    ? `<div class="rs-kv"><span class="k">多源冲突台账</span><span class="v">${view.conflicts.ledgerError ? esc(view.conflicts.ledgerError) : (view.conflicts.count > 0 ? `${view.conflicts.count} 条超容差冲突（绝不平均）：${view.conflicts.recent.slice(0, 3).map((c) => `${esc(c.dataset)}/${esc(c.symbol)}@${esc(c.date)}`).join("，")}` : "0 条冲突")}</span></div>`
    : "";
  const pitHtml = view.pitSummary
    ? `<div class="rs-kv"><span class="k">PIT 发布时间覆盖</span><span class="v">已核验 ${view.pitSummary.verifiedCount} · 部分 ${view.pitSummary.partialCount} · 未核验 ${view.pitSummary.unverifiedCount}</span></div>`
    : "";
  const etlHtml = view.etlStatus
    ? `<div class="rs-kv"><span class="k">增量 ETL 最近状态</span><span class="v">${esc(view.etlStatus.evalDate)}（目标日 ${esc(view.etlStatus.targetTradeDay)}）· ${esc(view.etlStatus.gateStatus)}${view.etlStatus.dryRun ? " · dry-run" : ""} · 待更 ${view.etlStatus.dueCount} / 跳过 ${view.etlStatus.skippedCount}${view.etlStatus.failedCount > 0 ? ` / 失败 ${view.etlStatus.failedCount}` : ""}</span></div>`
    : "";
  const failuresHtml = view.qualityFailures.length
    ? `<div class="rs-note">质量告警（${view.qualityFailures.length} 项）：${view.qualityFailures.map((q) => `${esc(q.target)}[${esc(q.reasonCode)}] ${esc(q.detail)}`).join("；")}</div>`
    : "";
  return `<div class="health-summary" role="status">${esc(summary)}</div>
  ${error ? `<div class="settings-status err">${esc(error)}</div>` : ""}
  <details class="health-details"><summary>逐来源、归档、冲突与 PIT 明细（${view.sources.length} 项）</summary>
    <div class="report-status">${view.sources.map((s) => `<div class="rs-kv"><span class="k">${esc(s.label || s.key)}</span><span class="v">${esc(RM.statusLabel(s.status) || "未知")} · ${esc(s.originLabel)} · 数据日期 ${esc(s.dataDate || "—")} · ${esc(s.reason || "—")}</span></div>`).join("")}
    ${rawHtml}${conflictHtml}${pitHtml}${etlHtml}
    ${dbRowsHtml}
    ${failuresHtml}
    ${view.gaps.length ? `<div class="rs-note">缺口：${esc(view.gaps.join("；"))}</div>` : ""}
    </div>
  </details>`;
}

async function refreshPackStatus() {
  if (IS_DEMO) return null;
  state.packStatusLoading = true;
  try {
    state.packStatus = await inv("get_pack_status");
    state.packStatusError = null;
  } catch (e) {
    state.packStatusError = String(e);
    state.packStatus = null;
  } finally {
    state.packStatusLoading = false;
  }
  return state.packStatus;
}

async function refreshPackHealth() {
  if (IS_DEMO) return null;
  state.packHealthLoading = true;
  try {
    state.packHealth = await inv("get_data_health");
    state.packHealthError = null;
  } catch (e) {
    state.packHealthError = String(e);
    state.packHealth = null;
  } finally {
    state.packHealthLoading = false;
  }
  return state.packHealth;
}

async function refreshPackState() {
  if (IS_DEMO) return;
  await Promise.all([refreshPackStatus(), refreshPackHealth()]);
}

function renderDataPanel(panel) {
  panel.innerHTML = `
    ${settingsPageHead("数据与本地库", "持仓、AI Key、报告、本地 Pack 与行情缓存都保存在本机；升级和卸载不会删除持仓与设置。", "服务与数据")}
    <div class="settings-stack">
      <section class="settings-card settings-card-summary">
        <div class="settings-card-head"><div><h3>存储概览</h3><p class="desc">查看数据目录、缓存占用与报告份数；清理缓存不会影响持仓和报告。</p></div></div>
        <div class="settings-section" id="data-status"><div class="settings-status">读取状态…</div></div>
        <div class="setting-actions">
          <button class="btn btn-ghost btn-sm" id="btn-clear-cache">清空行情缓存</button>
          <button class="btn btn-ghost btn-sm" id="btn-open-reports-dir">${icon("external")}打开报告目录</button>
          <button class="btn btn-ghost btn-sm" id="btn-open-data">${icon("external")}打开数据目录</button>
          ${IS_DEMO ? `<button class="btn btn-ghost btn-sm" id="btn-reset-demo">重置演示数据</button>` : ""}
        </div>
        <div class="settings-status" id="data-msg" role="status" aria-live="polite" aria-atomic="true"></div>
      </section>
      <div class="settings-grid settings-grid-data">
        <section class="settings-card" aria-labelledby="pack-status-title">
          <div class="settings-card-head"><div><h3 id="pack-status-title">本地 Pack</h3><p class="desc">当前 Pack 与刷新来源；更新/回滚只会改本地 Pack，不会写入持仓。</p></div></div>
          <div id="pack-status-body"><div class="settings-status">读取状态…</div></div>
          <div class="setting-actions">
            ${IS_DEMO ? "" : `
              <button class="btn btn-primary btn-sm" id="btn-update-pack">更新 Pack</button>
              <button class="btn btn-ghost btn-sm" id="btn-rollback-pack">回滚 Pack</button>
              <button class="btn btn-ghost btn-sm" id="btn-import-pack-db">导入到底库</button>`}
          </div>
          <div class="settings-status" id="pack-msg" role="status" aria-live="polite" aria-atomic="true"></div>
        </section>
        <section class="settings-card" aria-labelledby="health-title">
          <div class="settings-card-head"><div><h3 id="health-title">数据健康</h3><p class="desc">当前 data_mode、逐来源 origin 与缺口；仅展示，不把本地 Pack 当刷新来源。</p></div></div>
          <div id="pack-health-body"><div class="settings-status">读取状态…</div></div>
        </section>
      </div>
    </div>`;
  const statusBox = $("#data-status");
  const msg = $("#data-msg");
  const packStatusBox = $("#pack-status-body");
  const packHealthBox = $("#pack-health-body");
  const packMsg = $("#pack-msg");
  const setMsg = (text, cls = "settings-status") => {
    if (msg && msg.isConnected) {
      msg.textContent = text;
      msg.className = cls;
    }
  };
  const setPackMsg = (text, cls = "settings-status") => {
    if (packMsg && packMsg.isConnected) {
      packMsg.textContent = text;
      packMsg.className = cls;
    }
  };
  let packBusy = false;
  const refresh = async () => {
    try {
      const st = await loadAppStatus(true);
      if (!statusBox || !statusBox.isConnected) return;
      statusBox.innerHTML = `<div class="report-status">
        <div class="rs-kv data-path-row"><span class="k">数据目录</span><span class="v"><code class="data-path">${esc(st.data_dir)}</code><button type="button" class="btn btn-ghost btn-sm data-copy" id="copy-data-dir" aria-label="复制数据目录路径">复制路径</button></span></div>
        <div class="rs-kv"><span class="k">行情缓存</span><span class="v">${fmtBytes(st.cache_size)}</span></div>
        <div class="rs-kv"><span class="k">研判报告</span><span class="v">${finiteNumber(st.report_count) ?? 0} 份</span></div>
      </div>`;
      $("#copy-data-dir")?.addEventListener("click", async () => {
        try {
          await navigator.clipboard.writeText(st.data_dir);
          setMsg("数据目录已复制。", "settings-status ok");
        } catch (e) {
          setMsg("剪贴板不可用，请手动选择路径。", "settings-status");
        }
      });
    } catch (e) {
      if (statusBox && statusBox.isConnected) {
        statusBox.innerHTML = `<div class="settings-status err">读取失败：${esc(e)}</div>`;
      }
    }
  };
  const refreshPack = async () => {
    if (IS_DEMO) {
      // 网页预览不调用桌面 pack 命令；只展示“未接入”的说明。
      if (packStatusBox && packStatusBox.isConnected) {
        packStatusBox.innerHTML = packStatusHtml(null, "");
      }
      if (packHealthBox && packHealthBox.isConnected) {
        packHealthBox.innerHTML = packHealthHtml(null, "");
      }
      return;
    }
    try {
      await refreshPackState();
    } finally {
      if (packStatusBox && packStatusBox.isConnected) {
        packStatusBox.innerHTML = packStatusHtml(state.packStatus, state.packStatusError || "");
      }
      if (packHealthBox && packHealthBox.isConnected) {
        packHealthBox.innerHTML = packHealthHtml(state.packHealth, state.packHealthError || "");
      }
    }
  };
  refresh();
  refreshPack();
  $("#btn-clear-cache")?.addEventListener("click", async () => {
    if (!(await confirm("清空全部行情缓存（含历史缓存）？下次打开会重新拉取行情，持仓与报告不受影响。"))) return;
    try {
      await inv("clear_data_cache");
      setMsg("行情缓存已清空。", "settings-status ok");
      await refresh();
    } catch (e) {
      setMsg("清空失败：" + e, "settings-status err");
    }
  });
  $("#btn-open-data")?.addEventListener("click", () => inv("open_folder", { kind: "data" }).catch((e) => {
    setMsg("打开失败：" + e, "settings-status err");
  }));
  $("#btn-open-reports-dir")?.addEventListener("click", () => inv("open_folder", { kind: "reports" }).catch((e) => {
    setMsg("打开失败：" + e, "settings-status err");
  }));
  if (IS_DEMO) {
    $("#btn-reset-demo")?.addEventListener("click", async () => {
      if (!(await confirm("重置演示数据？将清空浏览器本地保存的持仓、资金纪律、关闭偏好与 AI 档案，并恢复初始演示数据。"))) return;
      try {
        await window.ShisuiBridge.resetDemoData();
        location.reload();
      } catch (e) {
        setMsg("重置失败：" + e, "settings-status err");
      }
    });
  } else {
    const setPackBusy = (on) => {
      packBusy = on;
      ["#btn-update-pack", "#btn-rollback-pack", "#btn-import-pack-db"].forEach((sel) => setBusyButton($(sel), on));
    };
    $("#btn-update-pack")?.addEventListener("click", async () => {
      const btn = $("#btn-update-pack");
      if (packBusy || btn?.getAttribute("aria-disabled") === "true") return;
      setPackBusy(true);
      setPackMsg("正在更新 Pack…");
      try {
        const res = await inv("update_pack");
        setPackMsg(`Pack 已更新：${res.pack_id}（as_of ${res.as_of}，build_mode ${res.build_mode}，rows ${res.rows}）${res.gaps?.length ? `，缺口 ${res.gaps.length} 项` : ""}`, "settings-status ok");
        await refreshPack();
      } catch (e) {
        setPackMsg("更新失败：" + e, "settings-status err");
        await refreshPack();
      } finally {
        setPackBusy(false);
      }
    });
    $("#btn-rollback-pack")?.addEventListener("click", async () => {
      const btn = $("#btn-rollback-pack");
      if (packBusy || btn?.getAttribute("aria-disabled") === "true") return;
      setPackBusy(true);
      setPackMsg("正在回滚 Pack…");
      try {
        const res = await inv("rollback_pack");
        setPackMsg(`Pack 已回滚：${res.pack_id}（as_of ${res.as_of}）`, "settings-status ok");
        await refreshPack();
      } catch (e) {
        setPackMsg("回滚失败：" + e, "settings-status err");
        await refreshPack();
      } finally {
        setPackBusy(false);
      }
    });
    $("#btn-import-pack-db")?.addEventListener("click", async () => {
      const btn = $("#btn-import-pack-db");
      if (packBusy || btn?.getAttribute("aria-disabled") === "true") return;
      setPackBusy(true);
      setPackMsg("正在导入离线 Pack 至本地 SQLite 底库…");
      try {
        const res = await inv("import_pack_to_db", {});
        setPackMsg(`已导入 ${res.rows_imported} 行至 shisui.db（Pack ${res.pack_id}）`, "settings-status ok");
        await refreshPack();
      } catch (e) {
        setPackMsg("底库导入失败：" + e, "settings-status err");
        await refreshPack();
      } finally {
        setPackBusy(false);
      }
    });
  }
}

let updateSheetRun = 0;

function relevantUpdateResult(info) {
  const last = info?.last_result;
  if (!last) return null;
  if (info?.available && info.latest && last.version && last.version !== info.latest) return null;
  if (!info?.available && info?.current && last.version === info.current && last.status !== "success") return null;
  return last;
}

function syncUpdateBadge() {
  const btn = $("#btn-update-badge");
  const text = $("#update-badge-text");
  if (!btn || !text) return;
  if (IS_SERVE) {
    btn.classList.remove("show", "warn");
    return;
  }
  const info = state.updateInfo;
  const last = relevantUpdateResult(info);
  const failed = Boolean(last && (last.status === "failed" || last.status === "running"));
  if (state.updateInstalling) {
    text.textContent = state.updatePhase === "verifying" ? "正在校验" : state.updatePhase === "installing" ? "正在准备安装" : "正在更新";
    btn.classList.add("show");
    btn.classList.remove("warn");
    btn.setAttribute("aria-label", "正在安装软件更新");
    return;
  }
  if (info?.available) {
    text.textContent = `更新 v${info.latest}`;
    btn.classList.add("show");
    btn.classList.toggle("warn", failed);
    btn.setAttribute("aria-label", `发现新版本 v${info.latest}，打开更新`);
    return;
  }
  if (failed) {
    text.textContent = "更新未完成";
    btn.classList.add("show", "warn");
    btn.setAttribute("aria-label", "上次更新未完成，打开更新");
    return;
  }
  btn.classList.remove("show", "warn");
  btn.setAttribute("aria-label", "打开软件更新");
}

function syncAboutUpdate() {
  const status = $("#update-status");
  if (!status) return;
  if (IS_SERVE) {
    status.className = "settings-status";
    status.textContent = "本地服务模式不提供安装更新，请使用桌面版";
    return;
  }
  const info = state.updateInfo;
  const last = relevantUpdateResult(info);
  status.className = "settings-status";
  if (state.updateInstalling) {
    status.textContent = state.updatePhase === "verifying" ? "正在校验本地安装包…" : state.updatePhase === "installing" ? "正在启动安装助手，软件即将关闭并自动重启…" : "安装程序已启动，软件即将重启…";
    return;
  }
  if (state.updateChecking) {
    status.textContent = "正在检查更新…";
    return;
  }
  if (state.updateError) {
    status.textContent = "更新失败：" + state.updateError;
    status.className = "settings-status err";
    return;
  }
  if (last && (last.status === "failed" || last.status === "running")) {
    status.textContent = last.status === "failed"
      ? `上次更新未完成：${last.message || "安装程序未完成"}`
      : "上次更新未完成：更新助手没有返回结果。";
    status.className = "settings-status err";
    return;
  }
  if (info?.error) {
    status.textContent = info.error;
    status.className = "settings-status err";
    return;
  }
  if (info?.available) {
    status.textContent = `发现新版本 v${info.latest}，点「检查更新」查看说明并安装。`;
    status.className = "settings-status ok";
    return;
  }
  if (info) {
    status.textContent = info.notes || `当前已是最新版本 v${info.current}`;
    return;
  }
  status.textContent = "";
}

async function checkForUpdates({ silent = false } = {}) {
  if (IS_SERVE) return state.updateInfo;
  if (state.updateChecking) return state.updateInfo;
  state.updateChecking = true;
  state.updateError = null;
  syncUpdateBadge();
  syncAboutUpdate();
  try {
    const info = await inv("check_update");
    state.updateInfo = info;
    window.ShisuiUpdateUI?.afterCheck?.(info);
    return info;
  } catch (e) {
    state.updateError = String(e);
    if (!silent) throw e;
    return state.updateInfo;
  } finally {
    state.updateChecking = false;
    syncUpdateBadge();
    syncAboutUpdate();
  }
}

function openUpdateSheet() {
  if (IS_SERVE) {
    syncAboutUpdate();
    return;
  }
  if (state.updateInstalling) return;
  const token = ++updateSheetRun;
  state.updatePhase = "idle";
  state.updatePercent = 0;
  state.updateMessage = "";
  state.updatePrepared = null;
  openSheet(`${sheetHead("软件更新")}<div id="update-sheet-body" class="sheet-body"></div>`, { kind: "update" });
  sheetCloseGuard = async () => !state.updateInstalling;
  (window.ShisuiUpdateUI?.check || window.runUpdateSheetCheck)?.(token);
}

let closePrefSeq = 0;

async function loadClosePref() {
  const seq = ++closePrefSeq;
  let value = null;
  try {
    value = await inv("get_close_pref");
  } catch (e) {
    value = null;
  }
  // 读取晚到不得覆盖期间用户已保存的新选择。
  if (seq !== closePrefSeq) return;
  state.closePref = value;
  syncClosePrefControls();
}

function syncClosePrefControls() {
  const current = state.closePref || "ask";
  document.querySelectorAll("[data-close-pref]").forEach((btn) => {
    const active = btn.dataset.closePref === current;
    btn.classList.toggle("active", active);
    btn.setAttribute("aria-pressed", active ? "true" : "false");
  });
}

async function saveClosePref(value) {
  const status = $("#close-pref-status");
  const seq = ++closePrefSeq;
  try {
    const saved = await inv("save_close_pref", { action: value });
    // 晚到的旧保存响应不得把新选择回填成旧状态。
    if (seq !== closePrefSeq) return;
    state.closePref = saved ?? null;
    syncClosePrefControls();
    if (status) {
      status.textContent =
        value === "ask"
          ? "已改为每次询问。"
          : value === "exit"
            ? "已改为退出程序。"
            : "已改为最小化到托盘。";
      status.className = "settings-status ok";
    }
  } catch (e) {
    // 旧请求的失败晚到，不得覆盖新选择已成功的提示。
    if (seq !== closePrefSeq) return;
    if (status) {
      status.textContent = "保存关闭行为失败：" + e;
      status.className = "settings-status err";
    }
  }
}

function openCloseChoiceSheet() {
  if (state.closeChoiceOpen) return;
  state.closeChoiceOpen = true;
  openSheet(`${sheetHead("关闭拾穗")}
    <div class="sub">请选择以后点 X 的默认行为；选择会被记住，可随时在「设置 → 启动与托盘」里修改。</div>
    <div class="sheet-actions" style="margin-top:18px;flex-wrap:wrap">
      <button class="btn btn-primary" id="close-choice-exit">退出程序</button>
      <button class="btn btn-ghost" id="close-choice-tray">最小化到托盘</button>
      <button class="btn btn-ghost" id="close-choice-cancel">取消</button>
    </div>
    <div class="settings-status" id="close-choice-status" role="status" aria-live="polite" aria-atomic="true"></div>`, { kind: "close" });
  $("#close-choice-exit")?.addEventListener("click", () => chooseCloseBehavior("exit"));
  $("#close-choice-tray")?.addEventListener("click", () => chooseCloseBehavior("tray"));
  $("#close-choice-cancel")?.addEventListener("click", () => {
    state.closeChoiceOpen = false;
    closeSheet();
  });
  sheetCloseGuard = async () => {
    // 弹层本身可以取消；选择完成后由 chooseCloseBehavior 复位并执行。
    state.closeChoiceOpen = false;
    return true;
  };
}

async function chooseCloseBehavior(value) {
  const status = $("#close-choice-status");
  try {
    await inv("save_close_pref", { action: value });
    state.closePref = value;
    if (value === "exit") {
      await inv("exit_app");
    } else if (value === "tray") {
      await inv("hide_to_tray");
    }
    state.closeChoiceOpen = false;
    closeSheet();
  } catch (e) {
    if (status) {
      status.textContent = "保存关闭行为失败：" + e;
      status.className = "settings-status err";
    }
  }
}

function renderAboutPanel(panel) {
  panel.innerHTML = `
    ${settingsPageHead("更新与关于", "查看当前版本、检查 Ed25519 签名更新与复制本机诊断信息。完全本地运行，行情来自公开接口。", "帮助与系统")}
    <div class="settings-stack">
      <div class="settings-grid">
        <section class="settings-card">
          <div class="settings-card-head"><div><h3>版本信息</h3><p class="desc">当前运行版本、研判框架与数据目录。</p></div></div>
          <div class="about-line"><span>版本</span><span id="about-version">—</span></div>
          <div class="about-line"><span>研判框架</span><span>《李大霄投资战略（第三版）》</span></div>
          <div class="about-line"><span>数据目录</span><span id="about-dir">—</span></div>
        </section>
        <section class="settings-card">
          <div class="settings-card-head"><div><h3>软件更新</h3><p class="desc">检查本机 updates 目录（清单需 Ed25519 签名）；安装时自动关闭并重启。</p></div></div>
          <div class="setting-actions">
            <button class="btn btn-ghost btn-sm" id="btn-open-updates">打开更新目录</button>
            <button class="btn btn-primary btn-sm" id="btn-check-update">检查更新</button>
          </div>
          <div class="settings-status" id="update-status" role="status" aria-live="polite" aria-atomic="true"></div>
        </section>
      </div>
      <section class="settings-card">
        <div class="settings-card-head"><div><h3>诊断</h3><p class="desc">复制版本 / 数据目录 / 缓存 / 最近运行摘要，便于反馈问题。</p></div></div>
        <div class="setting-actions">
          <button class="btn btn-ghost btn-sm" id="btn-copy-diagnostics">${icon("check")}复制诊断信息</button>
          <button class="btn btn-ghost btn-sm" id="btn-about-open-data">${icon("external")}打开数据目录</button>
        </div>
        <div class="settings-status" id="diagnostics-status" role="status" aria-live="polite" aria-atomic="true"></div>
      </section>
      <aside class="settings-note">${icon("info")}<span>关闭行为与启动选项在「启动与托盘」。框架推演不代表李大霄本人观点；分析仅供参考，不构成投资建议。PE 分位来自中证指数官网，股息率来自中证估值文件，两融/国债来自东方财富；汇金、社保、ETF 份额、北向资金无公开实时口径，界面会明确标注“需人工跟踪”，不做臆测。</span></aside>
    </div>`;
  (async () => {
    try {
      const st = await loadAppStatus(true);
      if ($("#about-version")) $("#about-version").textContent = `v${st.version}`;
      if ($("#about-dir")) $("#about-dir").textContent = st.data_dir;
    } catch (e) {}
  })();

  const updateStatus = $("#update-status");
  $("#btn-open-updates")?.addEventListener("click", () => {
    inv("open_folder", { kind: "updates" }).catch((e) => {
      if (updateStatus) {
        updateStatus.textContent = "打开更新目录失败：" + e;
        updateStatus.className = "settings-status err";
      }
    });
  });
  $("#btn-check-update")?.addEventListener("click", () => openUpdateSheet());
  // B4：复制诊断信息（不携带任何 Key/持仓内容）。
  $("#btn-copy-diagnostics")?.addEventListener("click", async () => {
    const status = $("#diagnostics-status");
    try {
      const st = await loadAppStatus(true);
      const lastRun = st.last_run ? "最近运行：成功" : "最近运行：—";
      const lastErr = st.last_error ? `最近错误：${st.last_error.slice(0, 120)}` : "最近错误：无";
      const text = [
        `拾穗 v${st.version}`,
        `数据目录：${st.data_dir}`,
        `行情缓存：${fmtBytes(st.cache_size)}；研判报告：${st.report_count} 份`,
        lastRun,
        lastErr,
      ].join("\n");
      let copied = false;
      try {
        await navigator.clipboard.writeText(text);
        copied = true;
      } catch (e) {
        copied = false;
      }
      if (copied && status) {
        status.textContent = "诊断信息已复制到剪贴板。";
        status.className = "settings-status ok";
      } else if (status) {
        // 剪贴板不可用：降级为可手动选择的文本。
        status.textContent = "剪贴板不可用，已下方展示可手动复制。";
        status.className = "settings-status";
        status.insertAdjacentHTML("beforeend", `<pre class="num" style="user-select:text;margin-top:6px">${esc(text)}</pre>`);
      }
    } catch (e) {
      if (status) {
        status.textContent = "生成诊断信息失败：" + e;
        status.className = "settings-status err";
      }
    }
  });
  $("#btn-about-open-data")?.addEventListener("click", () => inv("open_folder", { kind: "data" }).catch((e) => {
    const diagStatus = $("#diagnostics-status");
    if (diagStatus) {
      diagStatus.textContent = "打开数据目录失败：" + e;
      diagStatus.className = "settings-status err";
    }
  }));
  syncAboutUpdate();
}

/* ---------- AI 解读 ---------- */
function fallbackReview() {
  const model = RM.researchModel(state.market || {});
  const lines = [];
  lines.push(model.review ? model.review.summary : "价值研判模块未运行：本快照无市场观察。");
  const codes = new Set(state.rows.map((r) => String(r.code).trim()));
  const techs = RM.effectiveSignals(state.signals, state.signalsRev, state.holdingsRev)
    .signals.filter((v) => v.tech && codes.has(String(v.holding.code).trim()));
  if (techs.length) {
    lines.push("持仓技术观察（事实，不含指令）：");
    techs.forEach((v) => {
      const s = v.tech;
      const notable = s.observations.filter((o) => o.tone !== "neutral").slice(0, 2);
      lines.push(`· ${s.name || v.holding.code}（${v.holding.code}）：${RM.toneLabel(s.tone)}${notable.length ? "。" + notable.map((o) => o.label).join("；") : "。全部观察处于中性区间。"}`);
    });
  }
  lines.push("以上由规则自动生成，仅供参考，不构成投资建议。");
  return lines.join("\n");
}

/* ---------- AI 解读 ---------- */
let aiReviewSeq = 0;

async function openAiReview() {
  const seq = ++aiReviewSeq;
  // A3：点击 AI 即绑定持仓版本；配置等待、请求前、返回后都校验版本与弹层代次。
  const revAtOpen = state.holdingsRev;
  let sheetToken = 0;
  const signalsAtOpen = RM.effectiveSignals(state.signals, state.signalsRev, state.holdingsRev);
  if (signalsAtOpen.stale) {
    openSheet(`${sheetHead("AI 解读")}
      <div class="rs-note" id="ai-wait">持仓已变化，技术观察正在重算；当前没有可用于解读的有效信号。</div>
      <div class="sheet-actions">
        <button class="btn btn-primary" id="ai-retry-signals">重新计算技术观察</button>
        <span class="spacer"></span>
        <button class="btn btn-ghost" id="ai-close-wait">关闭</button>
      </div>`, { kind: "ai" });
    sheetToken = sheetSeq;
    $("#ai-retry-signals")?.addEventListener("click", async () => {
      await computeSignals();
      if (seq === aiReviewSeq && sheetToken === sheetSeq && state.sheetKind === "ai") openAiReview();
    });
    $("#ai-close-wait")?.addEventListener("click", () => requestCloseSheet());
    return;
  }
  if (!signalsAtOpen.signals.some((v) => v.tech)) {
    openSheet(`${sheetHead("AI 解读")}
      <div class="rs-note">暂无可解读的技术观察，请先添加持仓。</div>
      <div class="sheet-actions">
        <button class="btn btn-primary" id="ai-add-holding">${icon("plus")}添加持仓</button>
        <span class="spacer"></span>
        <button class="btn btn-ghost" id="ai-close-empty">关闭</button>
      </div>`, { kind: "ai" });
    $("#ai-add-holding")?.addEventListener("click", () => openHoldingForm(null));
    $("#ai-close-empty")?.addEventListener("click", () => requestCloseSheet());
    return;
  }
  openSheet(`${sheetHead("AI 解读")}
    <div class="rs-note ai-outbound-note" id="ai-sheet-outbound">${esc(RM.aiOutboundNote())}</div>
    <div class="ai-loading" id="ai-loading"><span class="spinner on"></span><span>正在生成解读…</span></div>
    <div id="ai-body" class="sheet-body"></div>`, { wide: true, kind: "ai" });
  sheetToken = sheetSeq;
  const body = $("#ai-body");
  const loading = $("#ai-loading");
  const gone = () => seq !== aiReviewSeq || !body || !body.isConnected;
  const signalsCurrent = () => state.signalsRev === state.holdingsRev;
  // A3：生产守卫——晚到的配置/AI 响应必须同时满足代次、持仓版本、信号版本与 DOM 连接。
  const aiAllowed = () => state.sheetKind === "ai" && VM.aiResultAllowed({
    requestSeq: seq,
    currentSeq: aiReviewSeq,
    revAtOpen,
    holdingsRev: state.holdingsRev,
    signalsRev: state.signalsRev,
    sheetConnected: !!(body && body.isConnected),
  });
  const abandon = (message) => {
    if (gone()) return;
    if (loading && loading.isConnected) loading.remove();
    body.innerHTML = `<div class="rs-note" id="ai-wait">${esc(message)}</div>
      <div class="sheet-actions">
        <button class="btn btn-primary" id="ai-retry-signals">重新计算技术观察</button>
        <span class="spacer"></span>
        <button class="btn btn-ghost" id="ai-close-wait">关闭</button>
      </div>`;
    $("#ai-retry-signals")?.addEventListener("click", async () => {
      await computeSignals();
      if (seq === aiReviewSeq && sheetToken === sheetSeq && state.sheetKind === "ai") openAiReview();
    });
    $("#ai-close-wait")?.addEventListener("click", () => requestCloseSheet());
  };

  let cfg = { base_url: "", model: "", configured: false, id: "", name: "" };
  let cfgErr = null;
  try {
    const view = AP.normalizeView(await inv("list_ai_providers"));
    const provider = AP.activeProvider(view.providers, view.active_id);
    cfg = provider
      ? { base_url: provider.base_url, model: provider.model, configured: provider.has_key, id: provider.id, name: provider.name }
      : cfg;
  } catch (e) {
    cfgErr = String(e);
  }
  // A3：配置等待期间换持仓/信号作废 → 退出加载状态并明确提示，不发送旧内容。
  if (!aiAllowed()) {
    abandon("持仓已变化或解读窗口已关闭，本次 AI 解读已取消；未发送旧内容。");
    return;
  }

  // B2：配置损坏/读取失败 ≠ 未配置——分开提示，模板解读入口都保留。
  if (cfgErr) {
    if (loading) loading.remove();
    body.innerHTML = `<div class="ai-review">${esc(fallbackReview())}</div>
      <div class="ai-meta" style="color:var(--red)">AI 配置读取失败，当前为模板解读：${esc(cfgErr)}</div>
      <div class="sheet-actions"><button class="btn btn-ghost btn-sm" id="ai-go-settings">检查 AI 设置</button></div>`;
    $("#ai-go-settings")?.addEventListener("click", () => {
      closeSheet();
      navigate("settings", { section: "ai" });
    });
    return;
  }

  if (!cfg.base_url || !cfg.model || !cfg.configured) {
    if (loading) loading.remove();
    body.innerHTML = `<div class="ai-review">${esc(fallbackReview())}</div>
      <div class="ai-meta">当前接口档案未配置完整（Base URL / 模型 / Key），当前为模板解读。</div>
      <div class="sheet-actions"><button class="btn btn-primary btn-sm" id="ai-go-settings">去模型设置</button></div>`;
    $("#ai-go-settings")?.addEventListener("click", () => {
      closeSheet();
      navigate("settings", { section: "ai" });
    });
    return;
  }

  // A4：本次模型选择——列表来自前端内存缓存（按 base_url）；无缓存保持原行为直发。
  // 选择只影响本次请求；「设为默认」在结果区另行确认。
  const cachedModels = state.aiModelsByBase[cfg.base_url] || [];

  const runGeneration = async (modelOverride) => {
    try {
      // A3：发送前用当前版本重算请求体；版本不一致时生产函数直接 blocked。
      if (!aiAllowed()) {
        abandon("持仓已变化，本次 AI 解读已取消；未发送任何旧持仓内容。");
        return;
      }
      const built = RM.buildAiPrompt(state.market, state.signals, state.rows, {
        signalsRev: state.signalsRev,
        holdingsRev: state.holdingsRev,
      });
      if (built.blocked) {
        abandon("技术观察与当前持仓版本不一致，本次 AI 解读已取消；未发送旧指标。");
        return;
      }
      const thisModel = modelOverride || cfg.model;
      const text = await inv("ai_chat", {
        prompt: built.prompt,
        base_url: cfg.base_url,
        api_key: "",
        model: thisModel,
        provider_id: cfg.id || null,
      });
      // A3：ai_chat 返回时持仓/信号/弹层代次已变 → 丢弃结果，不覆盖新弹层。
      if (!aiAllowed()) {
        abandon("持仓已变化或解读窗口已关闭，已丢弃本次 AI 返回结果。");
        return;
      }
      if (loading && loading.isConnected) loading.remove();
      const setDefaultBtn = thisModel !== cfg.model
        ? `<button class="btn btn-ghost btn-sm" id="ai-set-default">设为默认</button>`
        : "";
      // B4：首次生成不再阻塞；换模型重试放在结果区（不预先拦截）。
      const retryHtml = cachedModels.length
        ? `<div class="form-row"><label for="ai-retry-model">换模型重试</label><select id="ai-retry-model">
            ${cachedModels.map((m) => `<option value="${esc(m)}" ${m === thisModel ? "selected" : ""}>${esc(m)}</option>`).join("")}
            ${cachedModels.includes(thisModel) ? "" : `<option value="${esc(thisModel)}" selected>${esc(thisModel)}（本次）</option>`}
          </select></div>`
        : "";
      body.innerHTML = `<div class="ai-review">${esc(text)}</div>
        <div class="ai-meta">由 ${esc(thisModel)} 生成 · 分析仅供参考，不构成投资建议。</div>
        ${retryHtml}
        <div class="sheet-actions">${cachedModels.length ? `<button class="btn btn-ghost btn-sm" id="ai-retry">用所选模型重试</button>` : ""}${setDefaultBtn}</div>`;
      $("#ai-retry")?.addEventListener("click", () => {
        if (!aiAllowed()) {
          abandon("持仓已变化，本次 AI 解读已取消；未发送任何旧持仓内容。");
          return;
        }
        const chosen = document.getElementById("ai-retry-model")?.value?.trim() || cfg.model;
        body.innerHTML = `<div class="ai-loading" id="ai-loading"><span class="spinner on"></span><span>正在生成解读…</span></div>`;
        runGeneration(chosen);
      });
      $("#ai-set-default")?.addEventListener("click", async () => {
        const btn = $("#ai-set-default");
        if (!btn || btn.getAttribute("aria-disabled") === "true") return;
        btn.setAttribute("aria-disabled", "true");
        btn.setAttribute("aria-busy", "true");
        try {
          // 1.3.13：更新当前档案的默认模型；api_key 留空 = 保留已存 Key。
          const updated = AP.normalizeView(await inv("save_ai_provider", {
            provider: { id: cfg.id, name: cfg.name, base_url: cfg.base_url, model: thisModel, api_key: "" },
          }));
          state.aiProviders = updated;
          if (!aiAllowed() || !btn.isConnected) return;
          const meta = body.querySelector(".ai-meta");
          if (meta) meta.insertAdjacentHTML("beforeend", ` · 已设为默认`);
          btn.remove();
        } catch (err) {
          if (!btn.isConnected) return;
          btn.setAttribute("aria-disabled", "false");
          btn.removeAttribute("aria-busy");
          btn.textContent = "设为默认失败，点重试";
        }
      });
    } catch (e) {
      if (!aiAllowed()) {
        abandon("持仓已变化或解读窗口已关闭，本次 AI 调用结果已作废。");
        return;
      }
      if (loading && loading.isConnected) loading.remove();
      body.innerHTML = `<div class="ai-review">${esc(fallbackReview())}</div>
        <div class="ai-meta" style="color:var(--red)">AI 调用失败：${esc(e)}（已降级为模板解读）</div>
        <div class="sheet-actions"><button class="btn btn-ghost btn-sm" id="ai-go-settings">检查 AI 设置</button></div>`;
      $("#ai-go-settings")?.addEventListener("click", () => {
        closeSheet();
        navigate("settings", { section: "ai" });
      });
    }
  };

  // B4：点击一次即开始生成；本次模型选择只保留在结果区的「换模型重试」。
  runGeneration();
}

/* ---------- sheet ---------- */
const overlayEl = $("#overlay");
const sheetEl = $("#sheet");
const appEl = $("#app");
let lastFocused = null;
// 用户主动关闭前的守卫（如持仓表单未保存确认）；null 表示直接关闭。
let sheetCloseGuard = null;
// 弹层代次：确认期间弹层被替换/强制关闭后，旧回调不得误关新弹层。
let sheetSeq = 0;
let sheetClosePending = false;

function focusableIn(root) {
  return [...root.querySelectorAll(
    'a[href], button:not([disabled]), input:not([disabled]), select:not([disabled]), textarea:not([disabled]), summary, [contenteditable="true"], [tabindex]:not([tabindex="-1"])'
  )].filter((el) => el.getClientRects().length > 0 && !el.hidden);
}

function focusFirstInSheet() {
  // 打开弹层先回到顶部：表单优先聚焦首个可见输入框；详情等无输入框的弹层
  // 聚焦顶部关闭按钮，避免聚焦底部编辑按钮把 sheet 滚到末尾、看不到标的标题。
  sheetEl.scrollTop = 0;
  const field = [...sheetEl.querySelectorAll(
    'input:not([disabled]), select:not([disabled]), textarea:not([disabled])'
  )].find((el) => el.getClientRects().length > 0 && !el.hidden);
  const target = field || sheetEl.querySelector(".sheet-close") || sheetEl;
  target.focus({ preventScroll: true });
}

function openSheet(html, opts = {}) {
  sheetSeq += 1;
  sheetCloseGuard = null;
  const wasOpen = overlayEl.classList.contains("open");
  if (state.sheetChart) { try { state.sheetChart.dispose(); } catch (e) {} state.sheetChart = null; }
  if (!wasOpen) {
    // 记录打开前的焦点元素，关闭时归还；嵌套弹层（详情 → 编辑）不覆盖首次记录。
    lastFocused = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    appEl?.setAttribute("inert", "");
  }
  state.sheetKind = opts.kind || "generic";
  sheetEl.className = "sheet" + (opts.wide ? " sheet-wide" : "") + (opts.max ? " sheet-max" : "");
  sheetEl.innerHTML = html;
  const titleEl = sheetEl.querySelector(".sheet-title");
  if (titleEl) {
    if (!titleEl.id) titleEl.id = "sheet-title";
    sheetEl.setAttribute("aria-labelledby", titleEl.id);
  } else {
    sheetEl.removeAttribute("aria-labelledby");
  }
  overlayEl.classList.add("open");
  sheetEl.querySelector(".sheet-close")?.addEventListener("click", () => requestCloseSheet());
  // 等调用方本轮 DOM（如 renderImportShell）落地后再聚焦；无内容按钮（如 AI 弹层）时落到关闭按钮。
  requestAnimationFrame(() => { if (overlayEl.classList.contains("open")) focusFirstInSheet(); });
}

function closeSheet(opts = {}) {
  sheetSeq += 1;
  sheetCloseGuard = null;
  state.closeChoiceOpen = false;
  // 详情模态关闭：清除上下文；断点切换时由调用方保留 detailCode。
  if (state.detailSheetOpen && !opts.keepDetail) {
    state.detailSheetOpen = false;
    state.detailCode = null;
  }
  // 弹层关闭即作废进行中的 OCR 与 AI 解读请求：旧请求返回后不再回填。
  invalidateOcrRun();
  aiReviewSeq += 1;
  const wasOpen = overlayEl.classList.contains("open");
  overlayEl.classList.remove("open");
  state.sheetKind = null;
  sheetEl.innerHTML = "";
  if (state.sheetChart) { try { state.sheetChart.dispose(); } catch (e) {} state.sheetChart = null; }
  if (!wasOpen) return;
  appEl?.removeAttribute("inert");
  const target = lastFocused && lastFocused.isConnected ? lastFocused : null;
  lastFocused = null;
  // 保存/删除成功后调用方会紧接着重建页面，触发元素在这一帧内被移除；
  // 延后到下一帧再归还焦点，元素已消失时自然回退到当前导航或刷新按钮。
  requestAnimationFrame(() => {
    if (overlayEl.classList.contains("open")) return;
    const contextRefresh = Array.from(document.querySelectorAll(".context-bar [data-retry-market]")).find((b) => b.offsetParent);
    const fallback = document.querySelector(".nav-item.active") || contextRefresh;
    (target && target.isConnected ? target : fallback)?.focus?.();
  });
}

overlayEl.addEventListener("click", (e) => { if (e.target === overlayEl) requestCloseSheet(); });

// 用户主动关闭（Esc / 遮罩 / X / 取消 / 原生关闭转发）的统一入口：
// 先过 guard（未保存会弹确认；取消则保持原状），再强制关闭。
// 返回布尔值：true=弹层已关闭（或本来没开），false=被守卫拦截。
async function requestCloseSheet() {
  if (!overlayEl.classList.contains("open")) return true;
  if (sheetClosePending) return false;
  const token = sheetSeq;
  sheetClosePending = true;
  try {
    if (sheetCloseGuard) {
      let ok = false;
      try {
        ok = Boolean(await sheetCloseGuard());
      } catch (e) {
        if (window.console) console.error(e);
      }
      if (!ok || token !== sheetSeq || !overlayEl.classList.contains("open")) return false;
    }
    closeSheet();
    return true;
  } finally {
    sheetClosePending = false;
  }
}

document.addEventListener("keydown", (e) => {
  if (!overlayEl.classList.contains("open")) return;

  // Esc 由捕获阶段的统一监听处理（先过 guard）；这里只保留 Tab 焦点循环。
  if (e.key !== "Tab") return;

  const items = focusableIn(sheetEl);
  if (!items.length) {
    e.preventDefault();
    sheetEl.focus();
    return;
  }
  const first = items[0];
  const last = items[items.length - 1];
  const active = document.activeElement;

  if (e.shiftKey) {
    if (active === first || active === sheetEl || !sheetEl.contains(active)) {
      e.preventDefault();
      last.focus();
    }
  } else if (active === last || active === sheetEl || !sheetEl.contains(active)) {
    e.preventDefault();
    first.focus();
  }
});

function sheetHead(title) {
  return `<div class="sheet-head"><span class="sheet-title" id="sheet-title">${esc(title)}</span>
    <button class="sheet-close" aria-label="关闭">${icon("x")}</button></div>`;
}

/* ---------- 启动 ---------- */
let storedTheme = "dark";
try { storedTheme = localStorage.getItem("cm-theme"); } catch (e) {}
if (storedTheme !== "light" && storedTheme !== "dark" && storedTheme !== "system") {
  // 首次启动没有保存偏好时，跟随系统深浅色（记录为 system，系统变化即时生效）。
  storedTheme = "system";
}
try {
  densityName = localStorage.getItem("cm-density") === "compact" ? "compact" : "comfortable";
} catch (e) {}
// 用户保存过偏好就以保存值为准；否则首次启动跟随系统“减少动态效果”。
let storedMotion = null;
try { storedMotion = localStorage.getItem("cm-motion"); } catch (e) {}
if (storedMotion === "reduced" || storedMotion === "full") {
  motionName = storedMotion;
} else if (window.matchMedia && window.matchMedia("(prefers-reduced-motion: reduce)").matches) {
  motionName = "reduced";
}
applyDisplayPrefs();
let storedRail = "expanded";
try { storedRail = localStorage.getItem("cm-rail"); } catch (e) {}
applyRailState(storedRail, false);
applyTheme(storedTheme, false);
watchSystemTheme();
// 非桌面端常驻标识：demo 标明演示数据，serve 标明本机服务。
if (!IS_TAURI) {
  const foot = $("#workspace-foot");
  const chip = document.createElement("span");
  chip.className = "hint runtime-chip";
  chip.textContent = IS_SERVE ? "本地服务 · 本机数据" : "网页预览 · 演示数据";
  chip.title = IS_SERVE
    ? "数据来自本机 Rust 服务；行情与 AI 使用真实网络；截图 OCR、计划任务与安装更新请用桌面版"
    : "行情、组合审阅与 AI/OCR 为演示或不可用；持仓与设置只保存在浏览器本地存储。";
  foot?.insertBefore(chip, foot.querySelector(".spacer"));
}
$("#btn-theme").addEventListener("click", async () => {
  if (needsAiLeaveConfirm() && !(await confirmLeaveAiDirty())) return;
  // 快捷按钮只切显式深/浅；「跟随系统」只在外观设置里选择。
  applyTheme(AP.quickTheme(themeName));
});
$("#rail-toggle")?.addEventListener("click", () => {
  const next = $("#app")?.dataset.rail === "collapsed" ? "expanded" : "collapsed";
  applyRailState(next);
  $("#rail-toggle")?.focus();
});
setStatus();
loadMarket();
loadHoldings();
loadAppStatus().then(() => {
  if (IS_SERVE) {
    syncUpdateBadge();
    syncAboutUpdate();
    return;
  }
  checkForUpdates({ silent: true });
}).catch(() => {});
loadClosePref().catch(() => {});
// 原生窗口 X 的统一关闭协议：后端拦截关闭并转发意图（exit / tray / ask）。
// 弹层打开时先走草稿保护：未保存会弹确认，用户取消则窗口与草稿都保持原状；
// 「记住退出方式」不等于允许静默丢弃草稿。
window.__TAURI__?.event?.listen?.("app-close-requested", async (e) => {
  const action = typeof e?.payload === "string" ? e.payload : "ask";
  try {
    if (overlayEl.classList.contains("open")) {
      const closed = await requestCloseSheet();
      if (!closed) return; // 用户取消：草稿与焦点保持原样
    }
    if (action === "tray") {
      await inv("hide_to_tray");
    } else if (action === "exit") {
      await inv("exit_app");
    } else {
      openCloseChoiceSheet();
    }
  } catch (err) {
    if (window.console) console.error("处理关闭请求失败", err);
  }
});

(async () => {
  try {
    const p = await inv("dev_ocr_test");
    if (!p) return;
    openImportSheet();
    if (state.ocr.busy) return;
    // dev 钩子也必须先分配当前 run id；否则 runOcr 的代次校验会把请求
    // 当成陈旧响应丢弃，state.ocr.busy 永远停在 true。
    const runId = ++ocrRunSeq;
    state.ocr.runId = runId;
    state.ocr.pendingKind = "ocr";
    state.ocr.busy = true;
    setPickDisabled(true);
    await runOcr(p, runId);
  } catch (e) {
    if (window.console) console.error(e);
  }
})();

/* ---------- 全屏快捷键（F11 切换 / Esc 退出） ---------- */
let fullscreenKeyBusy = false;

// 捕获阶段注册：优先级为「弹层 > 打开的模型下拉框 > 详情面板 > 全屏 > 默认」。
// 弹层内 Esc 只走 requestCloseSheet（可触发未保存确认），绝不退出全屏；
// 模型下拉框或详情面板打开时 Esc 先收起并归还焦点，仍不退出全屏。
document.addEventListener("keydown", async (e) => {
  if (e.key === "Escape") {
    if (overlayEl.classList.contains("open")) {
      e.preventDefault();
      e.stopPropagation();
      await requestCloseSheet();
      return;
    }

    if (closeOpenModelPop()) {
      e.preventDefault();
      e.stopPropagation();
      return;
    }

    if (state.detailCode != null && currentPage === "holdings" && !overlayEl.classList.contains("open")) {
      e.preventDefault();
      e.stopPropagation();
      closeDetailPanel();
      return;
    }

    if (fullscreenKeyBusy) return;
    fullscreenKeyBusy = true;
    try {
      const active = await inv("is_fullscreen");
      if (active && !overlayEl.classList.contains("open")) {
        await inv("exit_fullscreen");
      }
    } catch (err) {
      // 忽略快捷键失败
    } finally {
      fullscreenKeyBusy = false;
    }
    return;
  }

  if (e.key !== "F11") return;
  // B5：F11 切换全屏；弹层打开时不穿透（也不触发浏览器默认行为）。
  e.preventDefault();
  if (overlayEl.classList.contains("open")) return;
  if (fullscreenKeyBusy) return;

  fullscreenKeyBusy = true;
  try {
    await inv("toggle_fullscreen");
  } catch (err) {
    // 忽略快捷键失败
  } finally {
    fullscreenKeyBusy = false;
  }
}, true);
