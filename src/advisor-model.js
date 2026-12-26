/* 私人投顾前端纯逻辑模型（UMD：浏览器暴露 window.AM，Node 单测可直接 require）。 */
(function (root, factory) {
  if (typeof module === "object" && module.exports) module.exports = factory();
  else root.AM = factory();
})(typeof globalThis !== "undefined" ? globalThis : this, function () {
  "use strict";

  const REPORT_FACTS_ANCHOR = "<!-- shisui-facts-anchor -->";
  const REPORT_META_PREFIX = "<!-- shisui-report-meta: ";
  const REPORT_META_SUFFIX = " -->";

  function splitDailyReportAnchor(content) {
    const raw = String(content ?? "");
    const idx = raw.indexOf(REPORT_FACTS_ANCHOR);
    if (idx < 0) {
      return {
        hasAdvisor: false,
        meta: null,
        advisorMd: "",
        factsMd: raw,
      };
    }
    const before = raw.slice(0, idx);
    const afterRaw = raw.slice(idx + REPORT_FACTS_ANCHOR.length);
    const factsMd = afterRaw.replace(/^\r?\n/, "");

    let meta = null;
    let body = before;
    if (before.startsWith(REPORT_META_PREFIX)) {
      const end = before.indexOf(REPORT_META_SUFFIX, REPORT_META_PREFIX.length);
      if (end > 0) {
        const jsonStr = before.slice(REPORT_META_PREFIX.length, end);
        try {
          meta = JSON.parse(jsonStr);
        } catch (e) {
          meta = null;
        }
        body = before.slice(end + REPORT_META_SUFFIX.length);
      }
    }
    const advisorMd = body.trim();
    return {
      hasAdvisor: Boolean(advisorMd),
      meta,
      advisorMd,
      factsMd,
    };
  }

  function createStreamState(runId) {
    return {
      runId: String(runId || ""),
      busy: Boolean(runId),
      stage: "",
      stageLabel: "",
      percent: null,
      downloadedBytes: null,
      totalBytes: null,
      speedBps: null,
      buffer: "",
      toolNotes: [],
      degraded: false,
      degradedReason: "",
      error: "",
    };
  }

  function reduceStreamState(prev, event) {
    const base = prev || createStreamState("");
    if (!event || typeof event !== "object") return base;
    if (base.runId && event.run_id && String(event.run_id) !== base.runId) {
      return base;
    }
    const kind = String(event.kind || "");
    if (kind === "stage") {
      const pct = typeof event.percent === "number" && Number.isFinite(event.percent)
        ? Math.max(0, Math.min(100, Math.round(event.percent)))
        : null;
      const dl = typeof event.downloaded_bytes === "number" && Number.isFinite(event.downloaded_bytes)
        ? Math.max(0, event.downloaded_bytes)
        : null;
      const tot = typeof event.total_bytes === "number" && Number.isFinite(event.total_bytes) && event.total_bytes > 0
        ? event.total_bytes
        : null;
      const spd = typeof event.speed_bps === "number" && Number.isFinite(event.speed_bps) && event.speed_bps > 0
        ? event.speed_bps
        : null;
      return {
        ...base,
        busy: true,
        stage: String(event.stage || ""),
        stageLabel: String(event.label || ""),
        percent: pct,
        downloadedBytes: dl,
        totalBytes: tot,
        speedBps: spd,
        error: "",
      };
    }
    if (kind === "delta") {
      return {
        ...base,
        busy: true,
        buffer: base.buffer + String(event.text || ""),
      };
    }
    if (kind === "tool_use") {
      const note = `${String(event.tool || "tool")}：${String(event.summary || "")}`.trim();
      return {
        ...base,
        busy: true,
        toolNotes: [...base.toolNotes.slice(-5), note],
      };
    }
    if (kind === "done") {
      return {
        ...base,
        busy: false,
        stage: "done",
        stageLabel: "",
        buffer: event.text != null ? String(event.text) : base.buffer,
        degraded: Boolean(event.degraded),
        degradedReason: String(event.degraded_reason || ""),
        error: "",
      };
    }
    if (kind === "error") {
      return {
        ...base,
        busy: false,
        stage: "error",
        stageLabel: "",
        error: String(event.message || "执行失败"),
      };
    }
    return base;
  }

  function engineBadgeModel(engine, opts) {
    const e = engine || {};
    const isDesktop = Boolean(opts && opts.isDesktop);
    const state = String(e.install_state || "not_installed");
    let stateLabel = "未安装";
    let tone = "muted";
    if (state === "ready") {
      stateLabel = e.server_running ? "已就绪 · 常驻中" : "已就绪";
      tone = "ok";
    } else if (state === "system_detected") {
      stateLabel = "检测到系统 CLI";
      tone = "info";
    } else if (state === "error") {
      stateLabel = "状态异常";
      tone = "warn";
    }
    const supportsAuto = Boolean(e.supports_auto_install);
    const managed = e.source_kind === "managed";
    return {
      stateLabel,
      tone,
      canInstall: isDesktop && supportsAuto,
      canImport: isDesktop && (e.id === "opencode" || e.id === "omp"),
      canUninstall: isDesktop && managed,
      canPickCustom: isDesktop && e.id === "custom_cli",
      desktopOnlyInstallHint: isDesktop ? "" : "安装、导入与卸载请在桌面版中操作",
    };
  }

  function quickAskPrompts(profile, reportDate) {
    const exp = String((profile && (profile.experience || profile.experience_level)) || "beginner");
    const day = reportDate ? `${reportDate} ` : "最近 ";
    const out = [
      {
        label: "查我没想到的盲区",
        prompt: `请基于${day}快照和我的持仓结构，专门指出 3 个我最容易忽视的隐性风险、相关性重叠或反方情景。`,
      },
      {
        label: "大白话翻译今日行情",
        prompt: `请用${exp === "beginner" ? "完全新手能听懂的大白话" : "清晰直观的语言"}总结${day}市场核心变化，并说明哪些只是短期噪音、哪些值得留心。`,
      },
      {
        label: "体检持仓分散与回撤",
        prompt: "按我当前的持仓比例和风险偏好，如果市场出现 15% 的阶段性回撤，我最薄弱的一环在哪里？应该提前检查哪几条纪律？",
      },
      {
        label: "估值锚与股债性价比",
        prompt: "按稳健价值与股债性价比视角，目前核心宽基估值处于什么位置？哪些指标缺失或偏旧需要我保持谨慎？",
      },
    ];
    return out;
  }

  function buildAdvisorMessageHtml(msg, esc, renderMd) {
    const m = msg || {};
    const role = m.role === "user" ? "user" : "assistant";
    const roleLabel = role === "user" ? "我的提问" : "私人投顾";
    const raw = String(m.content ?? "");
    const stamp = m.created_at ? String(m.created_at).slice(0, 16).replace("T", " ") : "";
    let bodyHtml;
    if (role === "user") {
      bodyHtml = `<p class="advisor-msg-text">${esc(raw).replace(/\r?\n/g, "<br>")}</p>`;
    } else {
      const rendered = typeof renderMd === "function" ? String(renderMd(raw)) : `<p>${esc(raw)}</p>`;
      // 双重防御：即便外部渲染器漏过滤，也剥离任何 script 标签。
      bodyHtml = rendered.replace(/<script\b[^>]*>[\s\S]*?<\/script>/gi, "");
    }
    return `<article class="advisor-msg advisor-msg-${role}">
      <header class="advisor-msg-head">
        <span class="advisor-msg-role">${esc(roleLabel)}</span>
        ${stamp ? `<time class="advisor-msg-time">${esc(stamp)}</time>` : ""}
      </header>
      <div class="advisor-msg-body">${bodyHtml}</div>
    </article>`;
  }

  const INSTALL_STAGES = Object.freeze([
    Object.freeze({ id: "fetch_release", label: "查询官方发布" }),
    Object.freeze({ id: "verify_checksum", label: "获取校验清单" }),
    Object.freeze({ id: "download", label: "下载安装包" }),
    Object.freeze({ id: "extract", label: "校验并解压" }),
    Object.freeze({ id: "verify", label: "自检与落盘" }),
  ]);

  function formatTransferSize(bytes) {
    const n = Number(bytes);
    if (!Number.isFinite(n) || n < 0) return "";
    if (n >= 1024 * 1024) return `${(n / (1024 * 1024)).toFixed(1)} MB`;
    if (n >= 1024) return `${(n / 1024).toFixed(0)} KB`;
    return `${Math.round(n)} B`;
  }

  function formatInstallProgressModel(stream) {
    const s = stream || {};
    const stageId = String(s.stage || "fetch_release");
    const activeIdx = INSTALL_STAGES.findIndex((st) => st.id === stageId);
    const resolvedIdx = activeIdx >= 0 ? activeIdx : 0;
    const steps = INSTALL_STAGES.map((st, idx) => ({
      id: st.id,
      label: st.label,
      state: idx < resolvedIdx ? "done" : idx === resolvedIdx ? "active" : "pending",
    }));
    const hasDeterminatePct = typeof s.percent === "number" && Number.isFinite(s.percent);
    const percent = hasDeterminatePct ? Math.max(0, Math.min(100, Math.round(s.percent))) : null;
    const indeterminate = !hasDeterminatePct || stageId === "fetch_release" || stageId === "verify_checksum";

    const parts = [];
    if (typeof s.downloadedBytes === "number" && s.downloadedBytes >= 0) {
      if (typeof s.totalBytes === "number" && s.totalBytes > 0) {
        parts.push(`${formatTransferSize(s.downloadedBytes)} / ${formatTransferSize(s.totalBytes)}`);
      } else if (s.downloadedBytes > 0) {
        parts.push(`已下载 ${formatTransferSize(s.downloadedBytes)}`);
      }
    }
    if (typeof s.speedBps === "number" && s.speedBps > 0) {
      parts.push(`${formatTransferSize(s.speedBps)}/s`);
    }
    return {
      stage: stageId,
      label: s.stageLabel || "正在连接官方发布源…",
      steps,
      percent,
      percentText: percent !== null && !indeterminate ? `${percent}%` : "进行中…",
      indeterminate,
      barWidth: percent !== null && !indeterminate ? percent : 35,
      detailText: parts.join(" · "),
    };
  }

  const EFFORT_LABELS = Object.freeze({
    none: "关闭 (none)",
    minimal: "极简 (minimal)",
    low: "低 (low)",
    medium: "中 (medium)",
    high: "高 (high)",
    xhigh: "极高 (xhigh)",
    max: "最强 (max)",
  });

  function reasoningEffortLabel(variant, defaultVariant) {
    const key = String(variant || "").trim();
    if (!key) {
      const def = String(defaultVariant || "").trim();
      if (def) {
        const defLabel = EFFORT_LABELS[def.toLowerCase()] || def;
        return `模型默认（${defLabel}）`;
      }
      return "模型默认";
    }
    return EFFORT_LABELS[key.toLowerCase()] || key;
  }

  function isFreeOpenCodeModel(m) {
    if (!m || typeof m !== "object") return false;
    if (typeof m.is_free === "boolean") return m.is_free;
    const pid = String(m.provider_id || "").trim();
    const mid = String(m.model_id || "").trim().toLowerCase();
    return pid === "opencode" && (mid.endsWith("-free") || mid === "big-pickle");
  }

  function providerGroupLabel(providerId, providerName) {
    const named = String(providerName || "").trim();
    if (named) return named;
    if (providerId === "opencode-go") return "OpenCode Go";
    if (providerId === "opencode") return "OpenCode API";
    if (providerId === "shisui") return "拾穗接口档案";
    return providerId || "其他提供方";
  }

  function providerGroupRank(providerId) {
    if (providerId === "opencode-go") return 0;
    if (providerId === "opencode") return 1;
    if (providerId === "shisui") return 3;
    return 2;
  }

  /**
   * 对齐 OpenCode 官方桌面端 `split_free_models` 与提供方排序：
   * - 付费/订阅模型按真实提供方分组（`OpenCode Go`、`OpenCode API`、其他已连接提供方、`拾穗接口档案`）；
   * - 免费模型（`cost.input === 0 && cost.output === 0`）单独归入末尾 `OpenCode 免费模型`，绝不与付费模型混在一起。
   */
  function groupOpenCodeModels(models) {
    const list = Array.isArray(models) ? models : [];
    const byProvider = new Map();
    const freeItems = [];
    for (const m of list) {
      if (!m || !m.id) continue;
      if (isFreeOpenCodeModel(m)) {
        freeItems.push(m);
        continue;
      }
      const pid = String(m.provider_id || (m.source === "shisui_profile" ? "shisui" : "other"));
      if (!byProvider.has(pid)) {
        byProvider.set(pid, {
          providerId: pid,
          label: providerGroupLabel(pid, m.provider_name),
          items: [],
        });
      }
      byProvider.get(pid).items.push(m);
    }
    const groups = Array.from(byProvider.values()).sort((a, b) => {
      const ra = providerGroupRank(a.providerId);
      const rb = providerGroupRank(b.providerId);
      if (ra !== rb) return ra - rb;
      return a.label.localeCompare(b.label);
    });
    if (freeItems.length) {
      groups.push({ providerId: "free:opencode", label: "OpenCode 免费模型", items: freeItems });
    }
    return groups;
  }

  function resolveOpenCodeModelSelection(models, selectedModelId, selectedEffort, opts) {
    const list = Array.isArray(models) ? models : [];
    const autoPickFirst = Boolean(opts && opts.autoPickFirst);
    const wantedModel = String(selectedModelId || "").trim();
    let matched = wantedModel ? list.find((m) => m && m.id === wantedModel) : null;
    if (!matched && !wantedModel && autoPickFirst && list.length) {
      // 首次自动导入且用户尚未显式选择时，优先预选首个付费/订阅模型（如 OpenCode Go / OpenCode API 付费模型）
      matched =
        list.find((m) => m && !isFreeOpenCodeModel(m) && m.provider_id === "opencode-go") ||
        list.find((m) => m && !isFreeOpenCodeModel(m) && m.provider_id !== "shisui") ||
        list.find((m) => m && !isFreeOpenCodeModel(m)) ||
        list[0] ||
        null;
    }
    const modelId = matched ? matched.id : wantedModel;
    const variants = matched && Array.isArray(matched.variants) ? matched.variants.filter(Boolean) : [];
    const defaultVariant = matched && matched.default_variant ? String(matched.default_variant) : "";
    const wantedEffort = String(selectedEffort || "").trim();
    const effort = wantedEffort && variants.includes(wantedEffort) ? wantedEffort : "";
    return {
      modelId,
      effort,
      variants,
      defaultVariant,
      matched: matched || null,
    };
  }

  return {
    REPORT_FACTS_ANCHOR,
    INSTALL_STAGES,
    splitDailyReportAnchor,
    createStreamState,
    reduceStreamState,
    formatInstallProgressModel,
    reasoningEffortLabel,
    groupOpenCodeModels,
    resolveOpenCodeModelSelection,
    engineBadgeModel,
    quickAskPrompts,
    buildAdvisorMessageHtml,
  };
});
