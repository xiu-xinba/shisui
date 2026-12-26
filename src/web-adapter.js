/* 浏览器本地适配器：普通浏览器 demo（含 file:// 与无 token 的 http 静态页）与
   --serve 的本地 File/Fullscreen 能力。
   桌面端加载时直接返回；serve 页面只允许本文件的本地命令，
   其余命令必须由 bridge 走 /api/invoke，且不得读写演示 localStorage。 */
(function () {
  "use strict";
  if (window.__TAURI__ && window.__TAURI__.core && window.__TAURI__.core.invoke) return;
  const serveTokenMeta = document.querySelector('meta[name="shisui-serve-token"]');
  const serveLocalOnly = Boolean(serveTokenMeta) || Boolean(window.ShisuiBridge && window.ShisuiBridge.isServe);

  const LOCAL_COMMANDS = new Set([
    "pick_holdings_file",
    "parse_holdings_file",
    "is_fullscreen",
    "toggle_fullscreen",
    "exit_fullscreen",
  ]);

  const KEYS = {
    holdings: "shisui.web.holdings.v1",
    prefs: "shisui.web.prefs.v1",
    discipline: "shisui.web.discipline.v1",
    providers: "shisui.web.providers.v1",
    advisorConfig: "shisui.web.advisor.config.v1",
    advisorStyles: "shisui.web.advisor.styles.v1",
    advisorSessions: "shisui.web.advisor.sessions.v1",
    advisorMessages: "shisui.web.advisor.messages.v1",
    advisorReports: "shisui.web.advisor.reports.v1",
  };
  const DISCIPLINE_FIELDS = ["surplus_confirmed", "no_leverage", "understandable", "risk_budget"];
  const CLOSE_ACTIONS = ["ask", "exit", "tray"];
  const fileTokens = new Map();
  const MAX_FILE_TOKENS = 8;
  const FILE_TOKEN_TTL_MS = 10 * 60 * 1000;
  let fileSeq = 0;
  let providerSeq = 0;

  function fixtures() {
    const api = window.ShisuiWebFixtures;
    if (!api) throw "web-fixtures.js 未加载";
    return api;
  }

  function importer() {
    const api = window.ShisuiWebImport;
    if (!api) throw "web-import-model.js 未加载";
    return api;
  }

  let cachedStorage = null;
  function storage() {
    if (cachedStorage) return cachedStorage;
    try {
      const area = window.localStorage;
      const probe = "__shisui_web_probe__";
      area.setItem(probe, "1");
      area.removeItem(probe);
      cachedStorage = area;
      return area;
    } catch (e) {
      throw "浏览器本地存储不可用；请允许此页面使用本地存储，或改用桌面版。";
    }
  }

  function readRaw(key) {
    return storage().getItem(key);
  }

  function readJson(key, fallback) {
    const raw = readRaw(key);
    if (raw == null) return fallback;
    try {
      return JSON.parse(raw);
    } catch (e) {
      throw `浏览器本地存储数据损坏（${key}）；可在「设置 → 数据与缓存」重置演示数据。`;
    }
  }

  function writeJson(key, value) {
    try {
      storage().setItem(key, JSON.stringify(value));
    } catch (e) {
      throw `写入浏览器本地存储失败：${e && e.message ? e.message : e}`;
    }
  }

  function normalizeStoredHolding(row) {
    const item = row && typeof row === "object" ? row : {};
    const blank = (value) => value == null || (typeof value === "string" && value.trim() === "");
    if (blank(item.cost) || blank(item.shares)) {
      throw "浏览器本地存储中的持仓缺少成本或份额；可在「设置 → 数据与缓存」重置演示数据。";
    }
    const cost = Number(item.cost);
    const shares = Number(item.shares);
    if (!Number.isFinite(cost) || !Number.isFinite(shares)) {
      throw "浏览器本地存储中的持仓数据无效；可在「设置 → 数据与缓存」重置演示数据。";
    }
    const out = { code: String(item.code ?? "").trim(), name: String(item.name ?? "").trim(), cost, shares };
    if (item.source != null) out.source = String(item.source);
    if (item.as_of != null) out.as_of = String(item.as_of);
    return out;
  }

  function ensureHoldingsRaw() {
    let raw = readRaw(KEYS.holdings);
    if (raw == null) {
      writeJson(KEYS.holdings, fixtures().demoHoldings());
      raw = readRaw(KEYS.holdings);
    }
    return raw;
  }

  function parseHoldingsRaw(raw) {
    let rows;
    try {
      rows = JSON.parse(raw);
    } catch (e) {
      throw "浏览器本地存储中的持仓数据损坏；可在「设置 → 数据与缓存」重置演示数据。";
    }
    if (!Array.isArray(rows)) {
      throw "浏览器本地存储中的持仓数据格式无效；可在「设置 → 数据与缓存」重置演示数据。";
    }
    return rows.map(normalizeStoredHolding);
  }

  function loadHoldings() {
    return parseHoldingsRaw(ensureHoldingsRaw());
  }

  /* 演示模式也实现与后端一致的内容修订：基于 localStorage 中 holdings JSON 的
     稳定哈希。crypto.subtle 不可用时退回确定性哈希；两者都不依赖内存状态，
     因此两个标签页可以对同一份存储做冲突检测。 */
  const ABSENT_REVISION = "sha256:absent";
  const HOLDINGS_CONFLICT = "HOLDINGS_CONFLICT: 持仓已在另一个窗口更新，请重新读取后再提交";

  function fallbackRevision(text) {
    let h1 = 0x811c9dc5;
    let h2 = 0x01000193;
    for (let i = 0; i < text.length; i++) {
      const c = text.charCodeAt(i);
      h1 = Math.imul(h1 ^ c, 0x01000193);
      h2 = Math.imul(h2 ^ c, 0x85ebca6b);
    }
    const hex = (n) => (n >>> 0).toString(16).padStart(8, "0");
    return "fallback:" + hex(h1) + hex(h2);
  }

  async function holdingsRevision(raw) {
    const text = String(raw ?? "");
    try {
      if (window.crypto && window.crypto.subtle && typeof TextEncoder === "function") {
        const digest = await window.crypto.subtle.digest("SHA-256", new TextEncoder().encode(text));
        return "sha256:" + Array.from(new Uint8Array(digest))
          .map((b) => b.toString(16).padStart(2, "0"))
          .join("");
      }
    } catch (e) {
      // 非安全上下文或浏览器限制：退回确定性内容指纹，语义仍是“内容变了”。
    }
    return fallbackRevision(text);
  }

  function withHoldingsLock(fn) {
    const locks = locksApi();
    if (!locks) return fn();
    return locks.request(HOLDINGS_LOCK_NAME, fn);
  }

  async function loadHoldingsState() {
    return withHoldingsLock(async () => {
      const raw = ensureHoldingsRaw();
      return {
        holdings: parseHoldingsRaw(raw),
        revision: await holdingsRevision(raw),
      };
    });
  }

  const HOLDINGS_LOCK_NAME = "shisui.web.holdings";

  /** Web Locks 在 file:// 等非安全上下文可能不可用；缺失时退回原有行为。 */
  function locksApi() {
    const nav = typeof window !== "undefined" ? window.navigator : undefined;
    return nav && nav.locks && typeof nav.locks.request === "function" ? nav.locks : null;
  }

  /** 与后端 save_holdings_checked 对齐：revision 不匹配时拒绝写入且不返回新数据。 */
  async function saveHoldingsChecked(args) {
    const rows = args && Array.isArray(args.holdings) ? args.holdings : null;
    if (!rows) throw "缺少持仓数据";
    const rawExpected = args ? (args.expected_revision ?? args.expectedRevision) : undefined;
    const expected = typeof rawExpected === "string" ? rawExpected : "";
    return withHoldingsLock(async () => saveHoldingsCheckedUnlocked(rows, expected));
  }

  async function saveHoldingsCheckedUnlocked(rows, expected) {
    const raw = readRaw(KEYS.holdings);
    const current = raw == null ? ABSENT_REVISION : await holdingsRevision(raw);
    if (!expected || expected !== current) throw HOLDINGS_CONFLICT;
    // 校验与写入之间不能再有 await：先同步重读当前 raw，await 期间被并发写入改过就冲突。
    // 并发同基线：先到者写入成功，后到者在此处失败，不会双双覆盖。
    const freshRaw = readRaw(KEYS.holdings);
    if (freshRaw !== raw) throw HOLDINGS_CONFLICT;
    const clean = rows.map(normalizeStoredHolding);
    writeJson(KEYS.holdings, clean);
    return { revision: await holdingsRevision(JSON.stringify(clean)) };
  }

  function saveHoldings(args) {
    const rows = args && Array.isArray(args.holdings) ? args.holdings : null;
    if (!rows) throw "缺少持仓数据";
    const clean = rows.map(normalizeStoredHolding);
    return withHoldingsLock(async () => {
      writeJson(KEYS.holdings, clean);
      return { ok: true };
    });
  }

  function prefs() {
    const value = readJson(KEYS.prefs, {});
    return value && typeof value === "object" ? value : {};
  }

  function writePrefs(next) {
    writeJson(KEYS.prefs, next);
  }

  function getClosePref() {
    const action = prefs().close_action;
    return CLOSE_ACTIONS.includes(action) ? action : "ask";
  }

  function saveClosePref(args) {
    const action = String(args && args.action ? args.action : "").trim();
    if (!CLOSE_ACTIONS.includes(action)) throw `关闭行为无效：${action || "（空）"}`;
    const next = prefs();
    next.close_action = action;
    writePrefs(next);
    return action;
  }

  function getStartHidden() {
    return prefs().start_hidden === true;
  }

  function setStartHidden(args) {
    const next = prefs();
    next.start_hidden = Boolean(args && args.value);
    writePrefs(next);
    return null;
  }

  function discipline() {
    const value = readJson(KEYS.discipline, {});
    return value && typeof value === "object" ? value : {};
  }

  function getDiscipline() {
    return discipline();
  }

  function saveDiscipline(args) {
    const field = String(args && args.field ? args.field : "").trim();
    if (!DISCIPLINE_FIELDS.includes(field)) {
      throw `纪律字段无效：${field || "（空）"}（只能是 ${DISCIPLINE_FIELDS.join(" / ")}）`;
    }
    const next = discipline();
    next[field] = Boolean(args && args.value);
    writeJson(KEYS.discipline, next);
    const full = {};
    DISCIPLINE_FIELDS.forEach((key) => {
      full[key] = next[key] === true || next[key] === false ? next[key] : null;
    });
    return full;
  }

  function seedProviders() {
    return {
      active_id: "web-demo-opencode",
      providers: [{
        id: "web-demo-opencode",
        name: "OpenCode Go（演示）",
        base_url: "https://opencode.ai/zen/go/v1",
        model: "deepseek-v4.1-flash",
        api_key: "",
        updated_at: new Date().toISOString(),
      }],
    };
  }

  function providerStore() {
    const raw = readRaw(KEYS.providers);
    if (raw == null) {
      const seeded = seedProviders();
      writeJson(KEYS.providers, seeded);
      return seeded;
    }
    let parsed;
    try {
      parsed = JSON.parse(raw);
    } catch (e) {
      throw "浏览器本地存储中的 AI 档案损坏；可在「设置 → 数据与缓存」重置演示数据。";
    }
    const list = parsed && Array.isArray(parsed.providers) ? parsed.providers : [];
    const active = String(parsed && parsed.active_id ? parsed.active_id : "");
    // 历史版本可能把 Key 写过；读取时发现残留就立即清洗落盘，不等下一次保存。
    const hasLegacyKey = list.some((provider) =>
      provider && typeof provider === "object" && String(provider.api_key ?? "").trim() !== ""
    );
    const store = { active_id: active, providers: list };
    if (hasLegacyKey) writeJson(KEYS.providers, scrubProviderKeys(store));
    return store;
  }

  function providerView(store) {
    const list = (store.providers || []).filter((p) => p && String(p.id || "").trim());
    const activeId = list.some((p) => p.id === store.active_id) ? store.active_id : (list[0] ? list[0].id : "");
    return {
      active_id: activeId,
      providers: list.map((p) => ({
        id: String(p.id),
        name: String(p.name ?? ""),
        base_url: String(p.base_url ?? ""),
        model: String(p.model ?? ""),
        // 网页模式没有模型调用，Key 无用途；即使历史记录里残留 Key，
        // 视图也一律按「未配置」展示，绝不把 Key 回显或当作可用凭据。
        has_key: false,
        updated_at: String(p.updated_at ?? ""),
      })),
    };
  }

  /** 写入前清洗所有历史 Key：网页模式永不保存 api_key。 */
  function scrubProviderKeys(store) {
    (store.providers || []).forEach((provider) => {
      if (provider && typeof provider === "object") provider.api_key = "";
    });
    return store;
  }

  function isPrivateIpv4Octets(a, b, c, d) {
    if (![a, b, c, d].every((n) => Number.isInteger(n) && n >= 0 && n <= 255)) return true;
    if (a === 0 || a === 10 || a === 127) return true;
    if (a === 100 && b >= 64 && b <= 127) return true;
    if (a === 169 && b === 254) return true;
    if (a === 172 && b >= 16 && b <= 31) return true;
    if (a === 192 && b === 168) return true;
    if (a === 192 && b === 0 && c === 0) return true;
    if (a === 192 && b === 0 && c === 2) return true;
    if (a === 198 && (b === 18 || b === 19)) return true;
    if (a === 198 && b === 51 && c === 100) return true;
    if (a === 203 && b === 0 && c === 113) return true;
    if (a >= 224) return true;
    return false;
  }

  function parseIpv6Segments(rawHost) {
    if (!rawHost || rawHost.includes("%")) return null;
    let addr = rawHost;
    const lastColon = addr.lastIndexOf(":");
    if (lastColon >= 0 && addr.slice(lastColon + 1).includes(".")) {
      const ipv4Part = addr.slice(lastColon + 1).match(/^(\d{1,3})\.(\d{1,3})\.(\d{1,3})\.(\d{1,3})$/);
      if (!ipv4Part) return null;
      const octs = ipv4Part.slice(1).map(Number);
      if (!octs.every((n) => n >= 0 && n <= 255)) return null;
      const hi = ((octs[0] << 8) | octs[1]).toString(16);
      const lo = ((octs[2] << 8) | octs[3]).toString(16);
      addr = `${addr.slice(0, lastColon + 1)}${hi}:${lo}`;
    }
    const halves = addr.split("::");
    if (halves.length > 2) return null;
    const parsePart = (part) => (part === "" ? [] : part.split(":"));
    const left = parsePart(halves[0]);
    const right = halves.length === 2 ? parsePart(halves[1]) : [];
    const total = left.length + right.length;
    if (halves.length === 1 && total !== 8) return null;
    if (halves.length === 2 && total >= 8) return null;
    const rawSegs = halves.length === 2
      ? [...left, ...Array(8 - total).fill("0"), ...right]
      : left;
    if (rawSegs.length !== 8) return null;
    const segs = [];
    for (const s of rawSegs) {
      if (!/^[0-9a-f]{1,4}$/.test(s)) return null;
      segs.push(parseInt(s, 16));
    }
    return segs;
  }

  function isPrivateHost(hostname) {
    const host = String(hostname || "")
      .trim()
      .toLowerCase()
      .replace(/^\[|\]$/g, "")
      .replace(/\.+$/, "");
    if (!host) return true;
    if (host === "localhost" || host.endsWith(".localhost")) return true;
    if (host.includes(":")) {
      const seg = parseIpv6Segments(host);
      if (!seg) return true;
      const zerosPrefix = (count) => seg.slice(0, count).every((v) => v === 0);
      if (zerosPrefix(8) || (zerosPrefix(7) && seg[7] === 1)) return true;
      const v4Mapped = zerosPrefix(5) && seg[5] === 0xffff;
      const v4Compatible = zerosPrefix(6);
      const nat64 = seg[0] === 0x0064 && seg[1] === 0xff9b && seg.slice(2, 6).every((v) => v === 0);
      if (v4Mapped || v4Compatible || nat64) {
        return isPrivateIpv4Octets(seg[6] >> 8, seg[6] & 0xff, seg[7] >> 8, seg[7] & 0xff);
      }
      if ((seg[0] & 0xfe00) === 0xfc00) return true; // fc00::/7
      if ((seg[0] & 0xffc0) === 0xfe80) return true; // fe80::/10
      if ((seg[0] & 0xff00) === 0xff00) return true; // ff00::/8
      if (seg[0] === 0x2001 && seg[1] === 0x0db8) return true; // 2001:db8::/32
      if (seg[0] === 0x0064 && seg[1] === 0xff9b) return true; // 64:ff9b:1::/48 等保留段
      return false;
    }
    const ipv4 = host.match(/^(\d{1,3})\.(\d{1,3})\.(\d{1,3})\.(\d{1,3})$/);
    if (!ipv4) return false;
    return isPrivateIpv4Octets(Number(ipv4[1]), Number(ipv4[2]), Number(ipv4[3]), Number(ipv4[4]));
  }

  function validateBaseUrl(baseUrl) {
    if (!/^https?:\/\//i.test(baseUrl)) throw "Base URL 需以 http:// 或 https:// 开头";
    let parsed;
    try {
      parsed = new URL(baseUrl);
    } catch (e) {
      throw "Base URL 格式无效";
    }
    if (isPrivateHost(parsed.hostname)) {
      throw "Base URL 指向本机或内网地址，网页预览不支持（与桌面版一致）";
    }
  }

  function listAiProviders() {
    return providerView(providerStore());
  }

  function saveAiProvider(args) {
    const input = args && args.provider && typeof args.provider === "object" ? args.provider : null;
    if (!input) throw "缺少接口档案数据";
    const name = String(input.name ?? "").trim();
    const baseUrl = String(input.base_url ?? "").trim().replace(/\/+$/, "");
    const model = String(input.model ?? "").trim();
    if (!name) throw "请填写档案名称";
    if (!baseUrl) throw "请填写 API Base URL";
    validateBaseUrl(baseUrl);

    const store = providerStore();
    const inputId = String(input.id ?? "").trim();
    const existingIndex = inputId ? store.providers.findIndex((p) => p.id === inputId) : -1;
    const id = existingIndex >= 0
      ? inputId
      : (inputId || `web-provider-${Date.now().toString(36)}-${++providerSeq}`);
    const record = {
      id,
      name,
      base_url: baseUrl,
      model,
      // 网页模式不调用模型接口，Key 没有任何用途；无论输入什么都只写空值。
      api_key: "",
      updated_at: new Date().toISOString(),
    };
    if (existingIndex >= 0) store.providers[existingIndex] = record;
    else store.providers.push(record);
    if (!store.active_id || !store.providers.some((p) => p.id === store.active_id)) {
      store.active_id = store.providers[0] ? store.providers[0].id : "";
    }
    writeJson(KEYS.providers, scrubProviderKeys(store));
    return providerView(store);
  }

  function deleteAiProvider(args) {
    const id = String(args && args.id ? args.id : "").trim();
    if (!id) throw "缺少要删除的档案 id";
    const store = providerStore();
    store.providers = store.providers.filter((p) => p.id !== id);
    if (store.active_id === id) {
      store.active_id = store.providers[0] ? store.providers[0].id : "";
    }
    writeJson(KEYS.providers, scrubProviderKeys(store));
    return providerView(store);
  }

  function setActiveAiProvider(args) {
    const id = String(args && args.id ? args.id : "").trim();
    const store = providerStore();
    if (!store.providers.some((p) => p.id === id)) throw "档案不存在或已被删除";
    store.active_id = id;
    writeJson(KEYS.providers, scrubProviderKeys(store));
    return providerView(store);
  }

  function formatLocalStamp(ms) {
    if (!Number.isFinite(Number(ms)) || Number(ms) <= 0) return null;
    const date = new Date(Number(ms));
    const pad = (n) => String(n).padStart(2, "0");
    return `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())} ${pad(date.getHours())}:${pad(date.getMinutes())}`;
  }

  function pruneFileTokens(now = Date.now()) {
    for (const [key, entry] of fileTokens) {
      if (!entry || now - entry.createdAt > FILE_TOKEN_TTL_MS) {
        fileTokens.delete(key);
      }
    }
    while (fileTokens.size >= MAX_FILE_TOKENS) {
      const oldest = fileTokens.keys().next().value;
      if (oldest === undefined) break;
      fileTokens.delete(oldest);
    }
  }

  function pickHoldingsFile() {
    return new Promise((resolve) => {
      const input = document.createElement("input");
      input.type = "file";
      input.accept = ".txt,.csv,.tsv";
      input.hidden = true;
      let settled = false;
      let focusTimer = 0;
      const cleanup = () => {
        window.removeEventListener("focus", onFocus);
        if (focusTimer) window.clearTimeout(focusTimer);
        input.remove();
      };
      const finish = (value) => {
        if (settled) return;
        settled = true;
        cleanup();
        resolve(value);
      };
      function onFocus() {
        if (focusTimer) window.clearTimeout(focusTimer);
        focusTimer = window.setTimeout(() => {
          if (!settled && (!input.files || input.files.length === 0)) finish(null);
        }, 400);
      }
      input.addEventListener("change", () => {
        const file = input.files && input.files[0];
        if (!file) {
          finish(null);
          return;
        }
        pruneFileTokens();
        const token = `web-file://${++fileSeq}`;
        fileTokens.set(token, { file, createdAt: Date.now() });
        finish(token);
      });
      input.addEventListener("cancel", () => finish(null));
      window.addEventListener("focus", onFocus);
      document.body.appendChild(input);
      input.click();
    });
  }

  async function parseHoldingsFile(args) {
    const token = String(args && args.path ? args.path : "");
    const entry = fileTokens.get(token);
    if (!entry || !entry.file || Date.now() - entry.createdAt > FILE_TOKEN_TTL_MS) {
      fileTokens.delete(token);
      throw "请重新选择持仓文件（文件会话已失效）";
    }
    fileTokens.delete(token);
    const file = entry.file;
    if (file.size === 0) throw "持仓文件为空";
    if (file.size > 5 * 1024 * 1024) throw "持仓文件超过 5MB 上限，拒绝导入";
    const buffer = await file.arrayBuffer();
    const api = importer();
    const text = api.decodeBytes(buffer);
    const asOf = api.contentDate(text);
    const parsed = api.parse(text, { source: file.name, asOf });
    return {
      rows: parsed.rows,
      skipped: parsed.skipped,
      skipped_detail: parsed.skippedDetail,
      source: file.name,
      as_of: asOf,
      as_of_known: asOf != null,
      file_modified: formatLocalStamp(file.lastModified),
    };
  }

  function isFullscreen() {
    return Boolean(document.fullscreenElement);
  }

  function toggleFullscreen() {
    if (document.fullscreenElement) {
      return document.exitFullscreen().then(() => null).catch(() => null);
    }
    const root = document.documentElement;
    if (root.requestFullscreen) {
      return root.requestFullscreen().then(() => null).catch(() => null);
    }
    return null;
  }

  function exitFullscreen() {
    if (document.fullscreenElement) {
      return document.exitFullscreen().then(() => null).catch(() => null);
    }
    return null;
  }

  const UNSUPPORTED = {
    open_folder: "网页预览无法打开本机文件夹",
    reveal_report: "网页预览无法在资源管理器中定位报告",
    run_report_now: "网页预览不生成每日研判报告",
    export_daily_report: "网页预览通过浏览器直接下载导出文件",
    set_daily_task: "网页预览不能创建或修改 Windows 计划任务",
    prepare_update: "网页预览不下载或校验桌面安装包",
    install_update: "网页预览不能安装桌面更新",
    build_research_snapshot: "网页预览不构建研报证据快照",
    generate_research_report: "网页预览不生成研报",
    save_research_bundle: "网页预览不能写入本机研报文件",
    export_research_bundle: "网页预览不能导出研报文件",
    export_evidence_pack: "网页预览不能导出证据包",
    import_research_bundle: "网页预览不能导入本机研报文件",
    parse_financial_text: "网页预览不解析财报文本",
    save_financial_report: "网页预览不能保存财报文件",
    fetch_ai_models: "网页预览不调用模型接口",
    ai_chat: "网页预览不调用 AI 接口（请在桌面版配置模型后使用）",
    pick_image: "截图 OCR 仅桌面版可用",
    run_ocr: "截图 OCR 仅桌面版可用",
    read_ocr_preview: "截图预览仅桌面版可用",
    install_advisor_engine: "CLI 引擎在线安装仅桌面版可用",
    import_advisor_engine_local: "离线安装包导入仅桌面版可用",
    uninstall_advisor_engine: "卸载受管 CLI 引擎仅桌面版可用",
    pick_advisor_engine_file: "本地 CLI 文件选择仅桌面版可用",
    exit_app: "网页预览不能退出程序",
    hide_to_tray: "网页预览没有系统托盘",
    get_pack_status: "网页预览不读写本机 Pack",
    get_data_health: "网页预览不读取本机数据健康",
    update_pack: "网页预览不能更新本机 Pack",
    rollback_pack: "网页预览不能回滚本机 Pack",
    import_pack_to_db: "网页预览不读写本机 SQLite 底库",
    fetch_stock_financials: "网页预览不支持在线拉取个股财报",
    get_data_source_tokens: "网页预览不读写扩展数据源密钥",
    set_data_source_token: "网页预览不读写扩展数据源密钥",
    sync_research_data: "网页预览不写入本机研究数据库（仅显示演示/缺失状态）",
    preview_sse50_financials_csv: "网页预览不能校验本机 CSV 财报",
    import_sse50_financials_csv: "网页预览不能导入本机 CSV 财报",
  };

  function demoHs300Evidence(args) {
    const asOf = String((args && (args.as_of ?? args.asOf)) || "2026-11-24");
    const cutoff = String((args && (args.knowledge_cutoff ?? args.knowledgeCutoff)) || asOf);
    const missingNote = "DEMO_PREVIEW_NO_LOCAL_RESEARCH_DB：网页预览不读取本机 SQLite 研究库，以下全部为演示缺失状态，不代填数字。";
    return {
      demo: true,
      index_code: "000300", as_of: asOf, knowledge_cutoff: cutoff, generated_at: "网页预览（演示/缺失）",
      constituents: { status: "missing", reason: "DEMO_PREVIEW_NO_LOCAL_RESEARCH_DB", coverage_start: null, observed_as_of: null, source: null, count: 0, items: [] },
      weights: { status: "missing", reason: "DEMO_PREVIEW_NO_LOCAL_RESEARCH_DB", weight_as_of: null, observed_as_of: null, source: null, count: 0, weighted_count: 0, total_weight: null, items: [] },
      breadth: { status: "missing", reason: "DEMO_PREVIEW_NO_LOCAL_RESEARCH_DB", trade_date: null, latest_available_trade_date: null, universe_as_of: null, method_version: "hs300-ma200-v1", expected_count: 0, eligible_count: 0, above_count: null, missing_count: 0, above_ma200_pct: null, source: null },
      etf_shares: { status: "missing", reason: missingNote, note: "份额变动估算，非官方净流入；演示模式不计算。", as_of: asOf, szse_status: "missing", szse_reason: "DEMO_PREVIEW_NO_LOCAL_RESEARCH_DB", funds: [{ fund_code: "510300", status: "missing", reason: "DEMO_PREVIEW_NO_LOCAL_RESEARCH_DB", trade_date: null, total_shares_10k: null, source: null, provisional: false, share_delta_10k: null, estimated_net_flow_cny: null, unit_nav: null, nav_date: null }] },
      announcements: { status: "missing", reason: "DEMO_PREVIEW_NO_LOCAL_RESEARCH_DB", security_code: null, knowledge_cutoff: cutoff, count: 0, items: [] },
      financials_pit: { status: "missing", reason: "DEMO_PREVIEW_NO_LOCAL_RESEARCH_DB", coverage_start: "", knowledge_cutoff: cutoff, coverage_partial: false, coverage_reason: null, sample_code: null, reports_count: 0, latest_disclosed_at: null },
      gaps: ["constituents: missing: DEMO_PREVIEW_NO_LOCAL_RESEARCH_DB", "breadth: missing: DEMO_PREVIEW_NO_LOCAL_RESEARCH_DB", "etf_shares: missing: DEMO_PREVIEW_NO_LOCAL_RESEARCH_DB", "announcements: missing: DEMO_PREVIEW_NO_LOCAL_RESEARCH_DB", "financials_pit: missing: DEMO_PREVIEW_NO_LOCAL_RESEARCH_DB"],
      notes: [missingNote, "广度口径：沪深300 PIT 成分等权 % above MA200；全市场 A 股广度本轮不做，保持 missing。", "份额变动估算，非官方净流入。", "仅展示研究证据/缺口，不构成统一评分、买卖指令或收益承诺。"],
    };
  }

  function demoSse50Evidence(args) {
    const asOf = String((args && (args.as_of ?? args.asOf)) || "2026-12-17");
    const cutoff = String((args && (args.knowledge_cutoff ?? args.knowledgeCutoff)) || asOf);
    const missing = "DEMO_PREVIEW_NO_LOCAL_RESEARCH_DB";
    const missingCard = (kind, title) => ({
      kind, title, conclusion: "不在能力圈", facts: [], gaps: [{ field: "research", reason: missing, message: "网页预览不读取本机 SQLite/静态名单；请在桌面版查看" }],
      notes: ["演示/缺失状态：不代填任何财务或估值数字。"],
    });
    return {
      demo: true, index_code: "000016", index_name: "上证50", as_of: asOf, knowledge_cutoff: cutoff,
      generated_at: "网页预览（演示/缺失）", rule_version: "sse50-card/v1", universe_as_of: "2026-12-16",
      selected_code: "—", constituents: [], templates: [],
      stock: {
        code: "—", name: "演示缺失", industry_template: "待归类", template_known: false, universe_source_note: missing,
        financials: { status: "missing", reports_count: 0, annual_reports_used: 0, latest_disclosed_at: null, coverage_start: "", knowledge_cutoff: cutoff, coverage_partial: false, coverage_reason: null },
        cards: { quality: missingCard("quality", "质量卡"), valuation: missingCard("valuation", "估值卡"), risk: missingCard("risk", "风险卡"), gap: missingCard("gap", "缺口卡") },
      },
    };
  }

  function demoOverseasResearch() {
    return {
      demo: true,
      schema: "shisui-overseas/1",
      generated_at: "网页预览（演示快照）",
      us_timezone: "America/New_York",
      cn_timezone: "Asia/Shanghai",
      us_calendar: {
        et_date: "2026-12-21",
        et_time: "16:35",
        et_offset: "EST",
        is_trading_day: true,
        holiday_name: null,
        early_close_name: null,
        session_status: "after_close",
        target_trade_date: "2026-12-21",
        calendar_source: "nyse_rule_7_2_builtin",
      },
      treasury: {
        status: "available",
        as_of: "2026-12-18",
        timezone: "America/New_York",
        source: "us_treasury_official (demo)",
        license_note: "美国财政部公开政府数据（演示预览，不联网）",
        y10_pct: 4.98,
        y2_pct: 4.81,
        spread_2s10s_pp: 0.17,
        tips10_pct: 2.84,
        tips_as_of: "2026-12-18",
        breakeven10_pct: 2.14,
        reason: null,
      },
      fx: {
        status: "available",
        pair: "USD/CNY",
        rate: 6.7083,
        as_of: "2026-12-21",
        published_at: "2026-12-21 09:15 CST",
        timezone: "Asia/Shanghai",
        source: "cfets_official (demo)",
        kind: "central_parity",
        reason: null,
      },
      indices: [
        {
          code: "SPX",
          name: "标普500",
          secid: "100.SPX",
          timezone: "America/New_York",
          status: "available",
          trade_date: "2026-12-18",
          close: 7337.78,
          change_1d_pct: 0.42,
          return_20d_pct: 2.15,
          ma200: 6680.4,
          ma200_position: "above",
          ma200_status: "available",
          samples: 260,
          source: "eastmoney_global_demo",
          valuation_status: "missing",
          valuation_reason: "OVERSEAS_INDEX_VALUATION_UNLICENSED",
          reason: null,
        },
        {
          code: "NDX100",
          name: "纳斯达克100",
          secid: "100.NDX100",
          timezone: "America/New_York",
          status: "available",
          trade_date: "2026-12-18",
          close: 27826.89,
          change_1d_pct: 0.65,
          return_20d_pct: 3.12,
          ma200: 24910.2,
          ma200_position: "above",
          ma200_status: "available",
          samples: 260,
          source: "eastmoney_global_demo",
          valuation_status: "missing",
          valuation_reason: "OVERSEAS_INDEX_VALUATION_UNLICENSED",
          reason: null,
        },
      ],
      qdii_etfs: [
        {
          fund_code: "513500",
          fund_name: "标普500ETF博时",
          tracks_index: "SPX",
          tracks_name: "标普500",
          currency: "CNY",
          timezone: "Asia/Shanghai",
          close: 2.6,
          close_date: "2026-12-21",
          unit_nav: 2.48,
          nav_date: "2026-12-18",
          premium_as_of: "2026-12-18",
          premium_pct: 0.81,
          premium_status: "stale",
          premium_reason: "NAV_LAGS_CLOSE",
          avg_amount_20d_yi: 4.5,
          source: "eastmoney_qdii_cny_demo",
        },
        {
          fund_code: "513100",
          fund_name: "纳指ETF国泰",
          tracks_index: "NDX100",
          tracks_name: "纳斯达克100",
          currency: "CNY",
          timezone: "Asia/Shanghai",
          close: 1.98,
          close_date: "2026-12-21",
          unit_nav: 1.92,
          nav_date: "2026-12-18",
          premium_as_of: "2026-12-18",
          premium_pct: 1.04,
          premium_status: "stale",
          premium_reason: "NAV_LAGS_CLOSE",
          avg_amount_20d_yi: 6.2,
          source: "eastmoney_qdii_cny_demo",
        },
      ],
      overlap_warning: "标普500 与纳斯达克100 头部大盘科技成分高度重叠；两者不合并评分，请勿把两只 QDII 持仓直接相加视作充分分散。",
      gaps: [
        "SPX:valuation:OVERSEAS_INDEX_VALUATION_UNLICENSED",
        "NDX100:valuation:OVERSEAS_INDEX_VALUATION_UNLICENSED",
        "513500:premium:NAV_LAGS_CLOSE",
        "513100:premium:NAV_LAGS_CLOSE",
      ],
      notes: [
        "网页预览使用演示快照，不发起外网请求；桌面版与本地服务模式按当日缓存直连官方公开数据源。",
        "独立海外资产域：不混入 A 股罗盘，不复用 A 股 PE / 股息 / 股债差。",
        "S&P 500 与 Nasdaq-100 官方指数估值未获许可前保持 missing（OVERSEAS_INDEX_VALUATION_UNLICENSED），不采用第三方替代估值。",
        "仅展示事实、口径与缺口，不构成任何投资建议或收益保证。",
      ],
    };
  }

  const DEMO_BUILTIN_STYLES = [
    {
      id: "lidaxiao-value",
      name: "李大霄书籍稳健价值风",
      description: "估值锚、股债性价比、大众情绪逆向、核心宽基与稳健心态纪律",
      builtin: true,
      body: "以公开书籍稳健价值框架解读估值、股债性价比与逆向纪律；不代表李大霄本人观点，不构成投资建议。",
    },
    {
      id: "beginner-mentor",
      name: "新手白话启蒙风",
      description: "大白话翻译当日市场变化、自动解释专业术语、提前点出新手情绪坑",
      builtin: true,
      body: "用通俗大白话解释当日市场与持仓结构，每个术语都附带一句话例子。",
    },
    {
      id: "balanced-defense",
      name: "均衡防守与配置风",
      description: "聚焦组合回撤控制、资产相关性分散、股债再平衡与纪律边界",
      builtin: true,
      body: "优先看集中度、相关性重叠与最坏情境下的回撤承受能力。",
    },
    {
      id: "macro-cycle",
      name: "宏观政策与景气追踪风",
      description: "结合宏观数据、政策表态、海外利率与板块景气周期",
      builtin: true,
      body: "先看利率与汇率约束，再看国内政策节奏与行业景气度。",
    },
  ];

  function demoDefaultAdvisorConfig() {
    return {
      default_engine_id: "opencode",
      default_style_id: "lidaxiao-value",
      share_absolute_amounts: false,
      allow_web_search: true,
      scheduled_task_use_advisor: false,
      profile: {
        experience: "beginner",
        risk_tolerance: "steady",
        horizon: "long",
        notes: "",
      },
      engines: {
        opencode: {
          custom_path: null,
          custom_args_template: null,
          credential_mode: "shisui_profile",
          external_cli_risk_accepted: false,
        },
        omp: {
          custom_path: null,
          custom_args_template: null,
          credential_mode: "shisui_profile",
          external_cli_risk_accepted: false,
        },
        custom_cli: {
          custom_path: null,
          custom_args_template: "--profile headless {prompt_file}",
          credential_mode: "shisui_profile",
          external_cli_risk_accepted: false,
        },
      },
    };
  }

  function demoAdvisorConfig() {
    const saved = readJson(KEYS.advisorConfig, null);
    if (!saved || typeof saved !== "object") return demoDefaultAdvisorConfig();
    return Object.assign(demoDefaultAdvisorConfig(), saved);
  }

  function demoSaveAdvisorConfig(args) {
    const cfg = args && args.config && typeof args.config === "object"
      ? Object.assign(demoDefaultAdvisorConfig(), args.config)
      : demoAdvisorConfig();
    writeJson(KEYS.advisorConfig, cfg);
    return cfg;
  }

  function demoAdvisorStyles() {
    const custom = readJson(KEYS.advisorStyles, []);
    return [...DEMO_BUILTIN_STYLES, ...(Array.isArray(custom) ? custom : [])];
  }

  function demoSaveAdvisorStyle(args) {
    const id = String((args && args.id) || "").trim().toLowerCase();
    if (!id || DEMO_BUILTIN_STYLES.some((s) => s.id === id)) {
      throw "非法或内置风格 ID，请使用小写字母/数字/连字符";
    }
    const item = {
      id,
      name: String((args && args.name) || id).trim(),
      description: String((args && args.description) || "").trim(),
      builtin: false,
      body: String((args && args.body) || "").trim(),
    };
    const custom = readJson(KEYS.advisorStyles, []).filter((s) => s.id !== id);
    custom.push(item);
    writeJson(KEYS.advisorStyles, custom);
    return item;
  }

  function demoDeleteAdvisorStyle(args) {
    const id = String((args && args.id) || "").trim();
    const custom = readJson(KEYS.advisorStyles, []).filter((s) => s.id !== id);
    writeJson(KEYS.advisorStyles, custom);
    return null;
  }

  function demoAdvisorEngines() {
    const cfg = demoAdvisorConfig();
    return [
      {
        id: "opencode",
        name: "OpenCode CLI（默认推荐）",
        tier: "tier1",
        recommended: true,
        install_state: "not_installed",
        source_kind: "none",
        binary_path: null,
        version: null,
        active: cfg.default_engine_id === "opencode",
        server_running: false,
        supports_auto_install: true,
        requires_risk_confirm: false,
        risk_accepted: false,
        credential_mode: (cfg.engines.opencode && cfg.engines.opencode.credential_mode) || "shisui_profile",
        notes: "网页演示模式：在桌面版可一键校验下载官方 OpenCode 并以只读沙箱运行。",
      },
      {
        id: "omp",
        name: "OMP (oh-my-pi)",
        tier: "tier2",
        recommended: false,
        install_state: "not_installed",
        source_kind: "none",
        binary_path: null,
        version: null,
        active: cfg.default_engine_id === "omp",
        server_running: false,
        supports_auto_install: true,
        requires_risk_confirm: true,
        risk_accepted: Boolean(cfg.engines.omp && cfg.engines.omp.external_cli_risk_accepted),
        credential_mode: (cfg.engines.omp && cfg.engines.omp.credential_mode) || "shisui_profile",
        notes: "网页演示模式：桌面版支持一键安装与外部 CLI 风险确认。",
      },
      {
        id: "custom_cli",
        name: "自定义 CLI（含 DSH 预设）",
        tier: "tier2",
        recommended: false,
        install_state: "not_installed",
        source_kind: "none",
        binary_path: null,
        version: null,
        active: cfg.default_engine_id === "custom_cli",
        server_running: false,
        supports_auto_install: false,
        requires_risk_confirm: true,
        risk_accepted: Boolean(cfg.engines.custom_cli && cfg.engines.custom_cli.external_cli_risk_accepted),
        credential_mode: (cfg.engines.custom_cli && cfg.engines.custom_cli.credential_mode) || "shisui_profile",
        notes: "网页演示模式：桌面版可指定本地 CLI 路径与 DSH 无头参数模板。",
      },
    ];
  }

  function demoExternalMcpInfo() {
    const cliPath = "E:\\Shisui\\shisui-cli.exe";
    const dataDir = "%APPDATA%\\ashare-quant";
    return {
      cli_path: cliPath,
      cli_available: true,
      agent_dir: "E:\\Shisui\\agent",
      data_dir: dataDir,
      opencode_mcp_json: JSON.stringify({
        $schema: "https://opencode.ai/config.json",
        mcp: {
          shisui: {
            type: "local",
            command: [cliPath, "mcp"],
            enabled: true,
            environment: { SHISUI_DATA_DIR: dataDir },
          },
        },
      }, null, 2),
      claude_mcp_json: JSON.stringify({
        mcpServers: {
          shisui: {
            command: cliPath,
            args: ["mcp"],
            env: { SHISUI_DATA_DIR: dataDir },
          },
        },
      }, null, 2),
      generic_mcp_json: JSON.stringify({
        mcpServers: {
          shisui: {
            type: "stdio",
            command: cliPath,
            args: ["mcp"],
            env: { SHISUI_DATA_DIR: dataDir },
          },
        },
      }, null, 2),
      opencode_cli_cmd: `"${cliPath}" mcp-config --host opencode`,
    };
  }

  function demoAdvisorReportBody(date, styleName, styleId) {
    const extraNotice = styleId === "lidaxiao-value"
      ? "本分析仅参考公开书籍方法论框架，**不代表李大霄本人观点**。"
      : "";
    return [
      `# ${date} 私人投顾深度研报（${styleName} · 网页演示）`,
      "",
      "## 一、今日市场主线与大白话解读",
      "- 今日沪深300温和整理、量能处于常态区间，市场并未进入情绪过热阶段，属于典型的“核心资产慢变量消化期”。",
      "- **估值与股债性价比**：与当前无风险利率相比，核心宽基仍具备中长期配置安全边际，不宜因单日小幅波动而频繁折腾。",
      "",
      "## 二、结合你持仓结构的体检",
      "- 当前演示组合宽基占比稳健，但需留意同类大盘风格重叠度；已按隐私默认仅按持仓比例分析，未外发绝对金额。",
      "",
      "## 三、你可能没注意到的风险与反方视角",
      "- **盲区 1（隐性相关性）**：表面持有多只 ETF，实则底层权重集中于同一批金融与消费龙头，回调时同步性会高于直觉。",
      "- **盲区 2（情绪纪律考验）**：当前看似平静，但若连续 3 日缩量阴跌，最容易在底部区域动摇原定余钱定投计划。",
      "- **反方推演**：如果后续海外利率再度走高或盈利增速低于预期，估值修复周期可能拉长至 2–3 个季度，请提前核对现金流安全垫。",
      "",
      `> **风险与边界声明**：${extraNotice} 以上内容由拾穗网页演示生成，仅供研究与自我检视参考，**不构成投资建议**。`,
    ].join("\n");
  }

  function demoOpenCodeModels() {
    return [
      {
        id: "opencode-go/subq-savant-1.5",
        provider_id: "opencode-go",
        provider_name: "OpenCode Go",
        model_id: "subq-savant-1.5",
        name: "SubQ Savant 1.5",
        variants: ["low", "high", "max"],
        default_variant: "high",
        is_free: false,
        source: "opencode",
      },
      {
        id: "opencode-go/muse-ember-1.1",
        provider_id: "opencode-go",
        provider_name: "OpenCode Go",
        model_id: "muse-ember-1.1",
        name: "Muse Ember 1.1",
        variants: ["minimal", "low", "medium", "high", "xhigh", "max"],
        default_variant: null,
        is_free: false,
        source: "opencode",
      },
      {
        id: "opencode-go/deepseek-v4.1-flash",
        provider_id: "opencode-go",
        provider_name: "OpenCode Go",
        model_id: "deepseek-v4.1-flash",
        name: "DeepSeek V4.1 Flash",
        variants: ["low", "high", "max"],
        default_variant: null,
        is_free: false,
        source: "opencode",
      },
      {
        id: "opencode/claude-sonnet-4-6",
        provider_id: "opencode",
        provider_name: "OpenCode API",
        model_id: "claude-sonnet-4-6",
        name: "Claude Sonnet 4.6",
        variants: ["low", "medium", "high"],
        default_variant: "medium",
        is_free: false,
        source: "opencode",
      },
      {
        id: "opencode/big-pickle",
        provider_id: "opencode",
        provider_name: "OpenCode API",
        model_id: "big-pickle",
        name: "Big Pickle",
        variants: [],
        default_variant: null,
        is_free: true,
        source: "opencode",
      },
      {
        id: "opencode/deepseek-v4.1-flash-free",
        provider_id: "opencode",
        provider_name: "OpenCode API",
        model_id: "deepseek-v4.1-flash-free",
        name: "DeepSeek V4.1 Flash Free",
        variants: ["low", "high", "max"],
        default_variant: null,
        is_free: true,
        source: "opencode",
      },
    ];
  }

  function demoGenerateAdvisorDailyReport(args) {
    const cfg = demoAdvisorConfig();
    const styleId = String((args && (args.style_id || args.styleId)) || cfg.default_style_id || "lidaxiao-value");
    const engineId = String((args && (args.engine_id || args.engineId)) || cfg.default_engine_id || "opencode");
    const modelId = String((args && (args.model_id || args.modelId)) || "").trim() || null;
    const reasoningEffort = String((args && (args.reasoning_effort || args.reasoningEffort)) || "").trim() || null;
    const styles = demoAdvisorStyles();
    const style = styles.find((s) => s.id === styleId) || DEMO_BUILTIN_STYLES[0];
    const baseDocs = demoDailyReportDocs();
    const reqId = String((args && (args.date_id || args.dateId)) || "").trim().replace(/-/g, "");
    const targetDoc = baseDocs.find((d) => d.id === reqId) || baseDocs[0];
    const anchor = "<!-- shisui-facts-anchor -->";
    const factsMd = targetDoc.content.includes(anchor)
      ? targetDoc.content.split(anchor)[1].replace(/^\r?\n/, "")
      : targetDoc.content;
    const sessionId = `demo-rep-${Date.now()}`;
    const meta = {
      engine_id: engineId,
      style_id: style.id,
      style_name: style.name,
      model_id: modelId,
      reasoning_effort: reasoningEffort,
      session_id: sessionId,
      core_date: targetDoc.date,
      generated_at: new Date().toISOString(),
      degraded: false,
      degraded_reason: null,
      based_on_latest_trading_day: true,
    };
    const aiBody = demoAdvisorReportBody(targetDoc.date, style.name, style.id);
    const composed = `<!-- shisui-report-meta: ${JSON.stringify(meta)} -->\n${aiBody}\n\n${anchor}\n${factsMd}`;
    const overrides = readJson(KEYS.advisorReports, {});
    overrides[targetDoc.id] = composed;
    writeJson(KEYS.advisorReports, overrides);
    const sessions = readJson(KEYS.advisorSessions, []);
    sessions.unshift({
      id: sessionId,
      kind: "daily_report",
      report_date: targetDoc.date,
      engine_id: engineId,
      style_id: style.id,
      external_session_id: null,
      title: `${targetDoc.date} 深度研报 · ${style.name}`,
      created_at: meta.generated_at,
      updated_at: meta.generated_at,
    });
    writeJson(KEYS.advisorSessions, sessions.slice(0, 30));
    const doc = {
      ...targetDoc,
      size_bytes: composed.length,
      updated_at: `${targetDoc.date} 16:15`,
      content: composed,
    };
    return { doc, meta, session_id: sessionId, run_id: `demo-run-${Date.now()}` };
  }

  function demoListAdvisorSessions() {
    const sessions = readJson(KEYS.advisorSessions, []);
    return Array.isArray(sessions) ? sessions : [];
  }

  function demoGetAdvisorSessionMessages(args) {
    const sid = String((args && (args.session_id || args.sessionId)) || "").trim();
    const map = readJson(KEYS.advisorMessages, {});
    return Array.isArray(map[sid]) ? map[sid] : [];
  }

  function demoSendAdvisorMessage(args) {
    const content = String((args && args.content) || "").trim();
    if (!content) throw "追问内容不能为空";
    const cfg = demoAdvisorConfig();
    const styleId = String((args && (args.style_id || args.styleId)) || cfg.default_style_id || "lidaxiao-value");
    const engineId = String((args && (args.engine_id || args.engineId)) || cfg.default_engine_id || "opencode");
    const styles = demoAdvisorStyles();
    const style = styles.find((s) => s.id === styleId) || DEMO_BUILTIN_STYLES[0];
    const sessions = demoListAdvisorSessions();
    let sid = String((args && (args.session_id || args.sessionId)) || "").trim();
    let session = sessions.find((s) => s.id === sid);
    const now = new Date().toISOString();
    if (!session) {
      sid = `demo-chat-${Date.now()}`;
      session = {
        id: sid,
        kind: "chat",
        report_date: (args && (args.report_date || args.reportDate)) || null,
        engine_id: engineId,
        style_id: style.id,
        external_session_id: null,
        title: content.slice(0, 24),
        created_at: now,
        updated_at: now,
      };
      sessions.unshift(session);
    } else {
      session.updated_at = now;
    }
    writeJson(KEYS.advisorSessions, sessions.slice(0, 30));
    const map = readJson(KEYS.advisorMessages, {});
    const list = Array.isArray(map[sid]) ? map[sid] : [];
    const userMsg = {
      id: `u-${Date.now()}`,
      session_id: sid,
      role: "user",
      content,
      meta_json: null,
      created_at: now,
    };
    const replyText = [
      `收到你的问题（当前风格：**${style.name}** · 网页演示响应）：`,
      "",
      `- **直接回应**：针对「${content.slice(0, 48)}」，先看仓位纪律与估值安全边际，而不是短期涨跌噪音。`,
      "- **容易忽略的视角**：请核对这笔决定是否满足「闲钱投资、不用杠杆、买得懂、承受得住回撤」四条底线。",
      "",
      "> **风险与边界声明**：以上为网页演示模拟回复，不代表任何个人观点，**不构成投资建议**。桌面版与本地服务模式会接入真实 OpenCode / CLI 投顾引擎。",
    ].join("\n");
    const assistantMsg = {
      id: `a-${Date.now() + 1}`,
      session_id: sid,
      role: "assistant",
      content: replyText,
      meta_json: JSON.stringify({ engine_id: engineId, style_id: style.id, degraded: false }),
      created_at: new Date(Date.now() + 10).toISOString(),
    };
    list.push(userMsg, assistantMsg);
    map[sid] = list;
    writeJson(KEYS.advisorMessages, map);
    return {
      session,
      user_message: userMsg,
      assistant_message: assistantMsg,
      run_id: `demo-chat-run-${Date.now()}`,
      engine_id: engineId,
      degraded: false,
      degraded_reason: null,
    };
  }

  function demoDeleteAdvisorSession(args) {
    const sid = String((args && (args.session_id || args.sessionId)) || "").trim();
    const sessions = demoListAdvisorSessions().filter((s) => s.id !== sid);
    writeJson(KEYS.advisorSessions, sessions);
    const map = readJson(KEYS.advisorMessages, {});
    delete map[sid];
    writeJson(KEYS.advisorMessages, map);
    return null;
  }

  function demoDailyReportDocs() {
    const overrides = readJson(KEYS.advisorReports, {});
    const mk = (id, date, temp, band, hs300) => {
      const baseFacts = [
        `# 拾穗 · 每日研判 ${date}（网页演示）`,
        "",
        "> 网页预览使用演示报告，不读取本机磁盘；桌面版与本地服务模式直接读取已生成的真实每日研判报告，需要时可导出为 Markdown 文件。",
        "",
        "## 一、市场观察（规则版本 shisui-market-review/1）",
        "",
        `**评估日 ${date} · 徽标：${band}**`,
        "",
        "| 观察 | 数值 | 状态 | 截至 | 原因码 |",
        "| --- | --- | --- | --- | --- |",
        `| 市场温度 | ${temp} / 100 | 可用 | ${date} | OK |`,
        `| 沪深300 | ${hs300} | 可用 | ${date} | OK |`,
        "",
        "## 二、说明",
        "",
        "- 本工具只陈述结构化证据与缺口，不提供任何交易建议。",
        "- 点击上方「导出文件…」可将当前报告保存为 `.md` 文件。",
      ].join("\n");
      const content = overrides && typeof overrides[id] === "string" ? overrides[id] : baseFacts;
      return {
        id,
        date,
        file_name: `report_${id}.md`,
        size_bytes: content.length,
        updated_at: `${date} 16:12`,
        content,
      };
    };
    return [
      mk("20261222", "2026-12-22", "54.2", "情绪与量能常态", "4012.35（+0.42%）"),
      mk("20261221", "2026-12-21", "51.8", "情绪与量能常态", "3995.58（-0.18%）"),
    ];
  }

  function demoListDailyReports() {
    return demoDailyReportDocs().map(({ content, ...meta }) => meta);
  }

  function demoReadDailyReport(args) {
    const docs = demoDailyReportDocs();
    const rawId = String((args && args.id) || "").trim().replace(/-/g, "");
    if (!rawId) return docs[0];
    const found = docs.find((d) => d.id === rawId);
    if (!found) throw `未找到日期为 ${rawId} 的演示报告`;
    return found;
  }

  const HANDLERS = {
    load_holdings: () => loadHoldings(),
    load_holdings_state: () => loadHoldingsState(),
    save_holdings: (args) => saveHoldings(args),
    save_holdings_checked: (args) => saveHoldingsChecked(args),
    get_quote_snapshot: (args) => fixtures().buildQuoteSnapshot(args && args.holdings),
    get_close_pref: () => getClosePref(),
    save_close_pref: (args) => saveClosePref(args),
    get_start_hidden: () => getStartHidden(),
    set_start_hidden: (args) => setStartHidden(args),
    get_discipline: () => getDiscipline(),
    save_discipline: (args) => saveDiscipline(args),
    list_ai_providers: () => listAiProviders(),
    save_ai_provider: (args) => saveAiProvider(args),
    delete_ai_provider: (args) => deleteAiProvider(args),
    set_active_ai_provider: (args) => setActiveAiProvider(args),
    pick_holdings_file: () => pickHoldingsFile(),
    parse_holdings_file: (args) => parseHoldingsFile(args),
    set_window_theme: () => null,
    is_fullscreen: () => isFullscreen(),
    toggle_fullscreen: () => toggleFullscreen(),
    exit_fullscreen: () => exitFullscreen(),
    clear_data_cache: () => null,
    check_update: () => ({
      current: "1.5.7-web",
      available: false,
      latest: null,
      notes: "网页预览不检查更新；请在桌面版检查。",
      file: null,
      size: null,
      source: "网页预览",
      error: null,
      last_result: null,
    }),
    fetch_market: () => fixtures().buildMarketSnapshot(),
    compute_signals: (args) => fixtures().buildSignals(args && args.holdings, args && args.quotes),
    get_portfolio_review: (args) => fixtures().buildPortfolioReview(args && args.holdings, args && args.quotes),
    get_etf_metrics: (args) => {
      const code = args && (args.fundCode ?? args.fund_code);
      return fixtures().buildEtfMetrics(String(code ?? ""));
    },
    fetch_quotas: () => fixtures().buildQuotaCards(),
    get_app_status: () => fixtures().buildAppStatus(),
    /* 1.4.0c：罗盘三命令在 demo 用明确标注的演示 fixtures，不读真实本机数据。 */
    get_compass_readiness: () => fixtures().buildCompassReadiness(),
    /* 1.4.0.1：前端改传 camelCase（indexCode）。演示处理器与 commands::dispatch 同口径，
       同时接受 index_code / indexCode（snake_case 优先）。 */
    get_compass_assessment: (args) => {
      const code = args && (args.index_code ?? args.indexCode);
      return fixtures().buildCompassAssessment(String(code ?? ""));
    },
    get_compass_walkforward_report: () => fixtures().buildCompassWalkforward(),
    get_hs300_research: (args) => demoHs300Evidence(args),
    get_sse50_research: (args) => demoSse50Evidence(args),
    get_overseas_research: () => demoOverseasResearch(),
    list_daily_reports: () => demoListDailyReports(),
    read_daily_report: (args) => demoReadDailyReport(args),
    get_advisor_config: () => demoAdvisorConfig(),
    save_advisor_config: (args) => demoSaveAdvisorConfig(args),
    list_advisor_styles: () => demoAdvisorStyles(),
    save_advisor_style: (args) => demoSaveAdvisorStyle(args),
    delete_advisor_style: (args) => demoDeleteAdvisorStyle(args),
    list_advisor_engines: () => demoAdvisorEngines(),
    list_opencode_models: () => demoOpenCodeModels(),
    check_advisor_engine_update: (args) => ({
      engine_id: String((args && (args.engine_id || args.engineId)) || "opencode"),
      current_version: null,
      latest_version: "demo-latest",
      has_update: false,
      release_url: null,
      asset_name: null,
      checksum_available: true,
    }),
    stop_advisor_engine: () => null,
    restart_advisor_engine: (args) => {
      const id = String((args && (args.engine_id || args.engineId)) || "opencode");
      return demoAdvisorEngines().find((e) => e.id === id) || demoAdvisorEngines()[0];
    },
    generate_advisor_daily_report: (args) => demoGenerateAdvisorDailyReport(args),
    get_external_mcp_info: () => demoExternalMcpInfo(),
    cancel_advisor_run: () => false,
    dev_ocr_test: () => null,
  };

  async function invoke(cmd, args) {
    try {
      if (serveLocalOnly && !LOCAL_COMMANDS.has(cmd)) {
        throw "本地服务模式下该命令必须通过 /api/invoke 执行";
      }
      const handler = HANDLERS[cmd];
      if (typeof handler === "function") return await handler(args || {});
      if (UNSUPPORTED[cmd]) {
        throw `网页预览不支持：${UNSUPPORTED[cmd]}；请在桌面版使用。`;
      }
      throw `网页预览不支持：命令「${cmd}」尚未适配；请在桌面版使用。`;
    } catch (e) {
      if (typeof e === "string") throw e;
      throw e && e.message ? String(e.message) : String(e);
    }
  }

  function resetDemoData() {
    if (serveLocalOnly) throw "本地服务模式不提供演示数据重置";
    const clear = () => {
      const area = storage();
      Object.values(KEYS).forEach((key) => area.removeItem(key));
      fileTokens.clear();
      return null;
    };
    const locks = locksApi();
    return locks ? locks.request(HOLDINGS_LOCK_NAME, clear) : clear();
  }

  window.ShisuiWebAdapter = { invoke, resetDemoData };
})();
