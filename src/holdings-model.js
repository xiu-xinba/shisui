/* 持仓领域模型：校验、去重与 copy-on-write 变更。浏览器挂 window.ShisuiHoldingsModel，Node 下 module.exports。 */
(function (root, factory) {
  "use strict";
  const api = factory();
  if (typeof module === "object" && module.exports) module.exports = api;
  if (root) root.ShisuiHoldingsModel = api;
})(typeof window !== "undefined" ? window : null, function () {
  "use strict";

  const CODE_RE = /^\d{6}$/;

  function normalizeRow(row) {
    const source = row && typeof row === "object" ? row : {};
    return {
      ...source,
      code: String(source.code ?? "").trim(),
      name: String(source.name ?? "").trim(),
      // null / "" / undefined 表示「未填写」，必须与「填写了 0」区分：
      // 统一归为 NaN，由 validateRow 报错，避免静默当成 0 合并。
      cost: source.cost == null || source.cost === "" ? NaN : Number(source.cost),
      shares: source.shares == null || source.shares === "" ? NaN : Number(source.shares),
    };
  }

  function validateRow(row) {
    const normalized = normalizeRow(row);
    if (!CODE_RE.test(normalized.code)) {
      return { row: normalized, error: "代码需为 6 位数字", field: "code" };
    }
    if (!Number.isFinite(normalized.cost)) {
      return { row: normalized, error: "成本价需为数字", field: "cost" };
    }
    if (!Number.isFinite(normalized.shares) || normalized.shares < 0) {
      return { row: normalized, error: "份额需为不小于 0 的数字", field: "shares" };
    }
    return { row: normalized, error: null, field: null };
  }

  function codeOf(row) {
    return String(row?.code ?? "").trim();
  }

  function upsert(rows, input, editIndex = null) {
    const base = (Array.isArray(rows) ? rows : []).slice();
    const editing = editIndex !== null && editIndex !== undefined;
    if (editing && (!Number.isInteger(editIndex) || editIndex < 0 || editIndex >= base.length)) {
      return { rows: null, error: "持仓位置无效", field: null };
    }

    const checked = validateRow(input);
    if (checked.error) {
      return { rows: null, error: checked.error, field: checked.field };
    }
    const row = checked.row;
    for (let i = 0; i < base.length; i++) {
      if (editing && i === editIndex) continue;
      if (codeOf(base[i]) === row.code) {
        return { rows: null, error: "该代码已在持仓中", field: "code" };
      }
    }

    if (editing) base[editIndex] = { ...base[editIndex], ...row };
    else base.push(row);
    return { rows: base, error: null, row };
  }

  function remove(rows, index) {
    if (!Array.isArray(rows) || !Number.isInteger(index) || index < 0 || index >= rows.length) {
      return { rows: null, error: "持仓位置无效" };
    }
    const next = rows.slice();
    next.splice(index, 1);
    return { rows: next, error: null };
  }

  function mergeOcr(rows, preview) {
    const next = (Array.isArray(rows) ? rows : []).slice();
    const list = Array.isArray(preview) ? preview : [];
    let added = 0;
    let updated = 0;
    let skipped = 0;

    for (const item of list) {
      const checked = validateRow(item);
      // 手动表单允许份额为 0；OCR 行没有实际份额，跳过，避免把已有持仓清零。
      if (checked.error || !(checked.row.shares > 0)) {
        skipped += 1;
        continue;
      }
      const row = checked.row;
      const existing = next.findIndex((x) => codeOf(x) === row.code);
      if (existing >= 0) {
        const { code, name, cost, shares, source, as_of, ...rest } = row;
        next[existing] = {
          ...next[existing],
          ...rest,
          code,
          name,
          cost,
          shares,
          ...(source != null ? { source } : {}),
          ...(as_of != null ? { as_of } : {}),
        };
        updated += 1;
      } else {
        next.push(row);
        added += 1;
      }
    }
    return { rows: next, added, updated, skipped };
  }

  function draftValue(value) {
    return String(value ?? "").trim();
  }

  // 表单未保存判断：四个可编辑字段按去空白后的字符串比较，入参不被修改。
  function isDraftDirty(original, draft) {
    const a = original && typeof original === "object" ? original : {};
    const b = draft && typeof draft === "object" ? draft : {};
    return ["code", "name", "cost", "shares"].some(
      (key) => draftValue(a[key]) !== draftValue(b[key])
    );
  }

  return { CODE_RE, normalizeRow, validateRow, upsert, remove, mergeOcr, isDraftDirty };
});
