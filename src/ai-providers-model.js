/* AI 接口档案前端纯模型：校验、序列化、当前档案与主题循环。浏览器挂 window.ShisuiAiProviders，Node 下 module.exports。 */
(function (root, factory) {
  "use strict";
  const api = factory();
  if (typeof module === "object" && module.exports) module.exports = api;
  if (root) root.ShisuiAiProviders = api;
})(typeof window !== "undefined" ? window : null, function () {
  "use strict";

  const THEMES = ["dark", "light", "system"];
  const THEME_LABELS = { dark: "深色", light: "浅色", system: "跟随系统" };

  function trim(value) {
    return value == null ? "" : String(value).trim();
  }

  function trimBase(baseUrl) {
    return trim(baseUrl).replace(/\/+$/, "");
  }

  /** 统一草稿：编辑器输入 → 可提交/可校验结构。api_key 只在前端短暂存在。 */
  function normalizeDraft(draft) {
    const source = draft && typeof draft === "object" ? draft : {};
    return {
      id: trim(source.id),
      name: trim(source.name),
      base_url: trimBase(source.base_url),
      api_key: trim(source.api_key),
      model: trim(source.model),
      isNew: !!source.isNew || !trim(source.id),
    };
  }

  function validateDraft(draft) {
    const d = normalizeDraft(draft);
    const errors = {};
    if (!d.name) errors.name = "请填写档案名称";
    if (!d.base_url) errors.base_url = "请填写 API Base URL";
    else if (!/^https?:\/\//i.test(d.base_url)) errors.base_url = "Base URL 需以 http:// 或 https:// 开头";
    return { ok: Object.keys(errors).length === 0, errors, draft: d };
  }

  function hostOf(baseUrl) {
    const base = trim(baseUrl);
    if (!base) return "";
    const rest = base.replace(/^https?:\/\//i, "");
    const authority = rest.split(/[/?#]/)[0] || "";
    return authority.replace(/^[^@]*@/, "");
  }

  function hasKey(provider) {
    if (!provider || typeof provider !== "object") return false;
    if (provider.has_key === true) return true;
    if (provider.has_key === false) return false;
    return !!trim(provider.api_key);
  }

  function keyLabel(provider) {
    return hasKey(provider) ? "已保存" : "未配置";
  }

  function modelLabel(provider) {
    const model = trim(provider && provider.model);
    return model || "未设置模型";
  }

  /** 后端脱敏视图 → 前端列表项（丢弃任何 key 字段，只保留 has_key）。 */
  function toView(provider) {
    const p = provider && typeof provider === "object" ? provider : {};
    return {
      id: trim(p.id),
      name: trim(p.name),
      base_url: trimBase(p.base_url),
      model: trim(p.model),
      has_key: hasKey(p),
      updated_at: trim(p.updated_at),
    };
  }

  function normalizeView(view) {
    const v = view && typeof view === "object" ? view : {};
    const list = Array.isArray(v.providers) ? v.providers.map(toView).filter((p) => p.id) : [];
    const activeId = trim(v.active_id);
    const active = list.some((p) => p.id === activeId) ? activeId : list.length ? list[0].id : "";
    return { active_id: active, providers: list };
  }

  function upsert(list, provider) {
    const items = Array.isArray(list) ? list.slice() : [];
    const p = toView(provider);
    if (!p.id) return items;
    const idx = items.findIndex((x) => x.id === p.id);
    if (idx >= 0) items[idx] = p;
    else items.push(p);
    return items;
  }

  function removeById(list, id) {
    const target = trim(id);
    return (Array.isArray(list) ? list : []).filter((p) => p.id !== target);
  }

  function findProvider(list, id) {
    const target = trim(id);
    return (Array.isArray(list) ? list : []).find((p) => p.id === target) || null;
  }

  function activeProvider(list, activeId) {
    const items = Array.isArray(list) ? list : [];
    return findProvider(items, activeId) || items[0] || null;
  }

  /** 删除后当前档案回退：删的不是当前 → 不变；删当前 → 剩余第一个；无剩余 → 空。 */
  function nextActiveAfterDelete(list, activeId, removedId) {
    const items = removeById(list, removedId);
    const current = trim(activeId);
    if (current && current !== trim(removedId)) return current;
    return items.length ? items[0].id : "";
  }

  /** 编辑器选中项：保持选中；不存在时落到当前档案；再没有就第一个/空。 */
  function pickSelection(list, selectedId, activeId) {
    const items = Array.isArray(list) ? list : [];
    const selected = findProvider(items, selectedId);
    if (selected) return selected.id;
    const active = findProvider(items, activeId);
    if (active) return active.id;
    return items.length ? items[0].id : "";
  }

  /** 已保存 provider（脱敏视图）→ 干净编辑草稿：不回填 Key，视为已保存档案。 */
  function draftFromProvider(provider) {
    if (!provider) return null;
    return normalizeDraft({
      id: provider.id,
      name: provider.name,
      base_url: provider.base_url,
      model: provider.model,
      api_key: "",
    });
  }

  /** 抛弃未保存编辑：保留已保存的选中档案，草稿为新的空草稿则回当前档案/第一个。 */
  function discardDraft(view, selectedId, activeId) {
    const v = normalizeView(view);
    const selected = pickSelection(v.providers, selectedId, activeId || v.active_id);
    return {
      selectedId: selected,
      draft: draftFromProvider(findProvider(v.providers, selected)),
      dirty: false,
    };
  }

  /** 快捷按钮只切显式深/浅：从跟随系统点一下也会落到实际的反色。 */
  function quickTheme(resolved) {
    return trim(resolved) === "light" ? "dark" : "light";
  }

  function themeLabel(mode) {
    const current = THEMES.indexOf(trim(mode)) >= 0 ? trim(mode) : "dark";
    return THEME_LABELS[current];
  }

  /** tooltip：跟随系统时显示“跟随系统（实际色）”，点击目标是快捷切换的反色。 */
  function themeTooltip(mode, resolved) {
    const current = THEMES.indexOf(trim(mode)) >= 0 ? trim(mode) : "dark";
    const actual = current === "system" ? (trim(resolved) === "light" ? "light" : "dark") : current;
    const currentLabel = current === "system"
      ? `跟随系统（${THEME_LABELS[actual]}）`
      : THEME_LABELS[current];
    return `当前：${currentLabel} · 点击切换到${THEME_LABELS[quickTheme(actual)]}`;
  }

  return {
    THEMES,
    THEME_LABELS,
    normalizeDraft,
    draftFromProvider,
    discardDraft,
    validateDraft,
    hostOf,
    hasKey,
    keyLabel,
    modelLabel,
    toView,
    normalizeView,
    upsert,
    removeById,
    findProvider,
    activeProvider,
    nextActiveAfterDelete,
    pickSelection,
    quickTheme,
    themeLabel,
    themeTooltip,
  };
});
