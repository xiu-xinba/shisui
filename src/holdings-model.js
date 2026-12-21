/* 持仓领域模型：校验、去重与 copy-on-write 变更。浏览器挂 window.ShisuiHoldingsModel，Node 下 module.exports。 */
(function (root, factory) {
  "use strict";
  const api = factory();
  if (typeof module === "object" && module.exports) module.exports = api;
  if (root) root.ShisuiHoldingsModel = api;
})(typeof window !== "undefined" ? window : null, function () {
  "use strict";

  const CODE_RE = /^\d{6}$/;

  function isBlank(value) {
    return value == null || (typeof value === "string" && value.trim() === "");
  }

  function normalizeRow(row) {
    const source = row && typeof row === "object" ? row : {};
    return {
      ...source,
      code: String(source.code ?? "").trim(),
      name: String(source.name ?? "").trim(),
      // null / "" / 纯空格 / undefined 表示「未填写」，必须与「填写了 0」区分：
      // 统一归为 NaN，由 validateRow 报错，避免静默当成 0 合并。
      cost: isBlank(source.cost) ? NaN : Number(source.cost),
      shares: isBlank(source.shares) ? NaN : Number(source.shares),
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

  function findDuplicateCodes(preview) {
    const list = Array.isArray(preview) ? preview : [];
    const byCode = new Map();
    for (let i = 0; i < list.length; i++) {
      const code = codeOf(list[i]);
      if (!CODE_RE.test(code)) continue;
      if (!byCode.has(code)) byCode.set(code, []);
      byCode.get(code).push(i);
    }
    const codes = [];
    const indices = new Set();
    const counts = {};
    for (const [code, idxs] of byCode.entries()) {
      if (idxs.length >= 2) {
        codes.push(code);
        counts[code] = idxs.length;
        for (const idx of idxs) indices.add(idx);
      }
    }
    return { codes, indices, counts };
  }

  function mergeOcr(rows, preview) {
    const next = (Array.isArray(rows) ? rows : []).slice();
    const list = Array.isArray(preview) ? preview : [];
    let added = 0;
    let updated = 0;
    let skipped = 0;
    const validRows = [];
    const seen = new Map();
    const duplicates = [];

    for (const item of list) {
      // B1：OCR 行必须逐行人工核对；未勾选“已核对”不得写入。
      if (item && item.requires_manual_review && item.reviewed !== true) {
        skipped += 1;
        continue;
      }
      const checked = validateRow(item);
      // 手动表单允许份额为 0；OCR 行没有实际份额，跳过，避免把已有持仓清零。
      if (checked.error || !(checked.row.shares > 0)) {
        skipped += 1;
        continue;
      }
      const row = checked.row;
      const count = (seen.get(row.code) || 0) + 1;
      seen.set(row.code, count);
      if (count === 2) duplicates.push(row.code);
      validRows.push(row);
    }

    // B-17：同一导入批次存在重复证券代码时，拒绝静默覆盖前一行。
    if (duplicates.length > 0) {
      return {
        rows: null,
        error: `导入批次包含重复证券代码（${duplicates.join("、")}），请先删除或修改重复行后再合并；不会静默覆盖前一行。`,
        duplicates,
        added: 0,
        updated: 0,
        skipped,
      };
    }

    for (const row of validRows) {
      const existing = next.findIndex((x) => codeOf(x) === row.code);
      if (existing >= 0) {
        // B1 日期语义：as_of_known=false（文件快照、日期未知）→ 连同新来源一起
        // 清除旧 as_of；as_of_known=true → 写入内容日期；未携带该标记（OCR/
        // 局部修改）→ 保留既有 as_of，不冒充新日期。
        const { code, name, cost, shares, source, as_of, as_of_known, ...rest } = row;
        const asOfPatch =
          "as_of_known" in row
            ? { as_of: as_of_known ? (as_of ?? null) : null }
            : as_of != null
              ? { as_of }
              : {};
        next[existing] = {
          ...next[existing],
          ...rest,
          code,
          // OCR/导入未识别名称时保留已有名称，不用空串覆盖。
          name: name || next[existing].name || "",
          cost,
          shares,
          ...(source != null ? { source } : {}),
          ...asOfPatch,
        };
        updated += 1;
      } else {
        next.push(row);
        added += 1;
      }
    }
    return { rows: next, added, updated, skipped, duplicates: [] };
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

  /* ---------- 持仓提交队列（A2，生产函数） ----------
     新增/编辑/删除/导入统一经此串行落盘：
     - 每个操作在出队时才通过 getRows() 读取最新持仓，再用调用方冻结的输入合并；
     - save=true 时默认调用 invoke("save_holdings")；生产端可注入 save(rows,
       expectedRevision)，用 load_holdings_state/save_holdings_checked 做冲突检测；
     - save 成功后才 setRows + onChanged；返回值作为新 revision 写回；
     - 保存失败（含 HOLDINGS_CONFLICT）：磁盘、内存与 revision 都不变，后续操作继续，
       调用方可重新读取后重试；
     - 测试与生产共用同一实现（Node 下 module.exports）。 */
  function createCommitQueue({
    invoke,
    getRows,
    setRows,
    onChanged,
    canSave,
    save,
    getRevision,
    setRevision,
  }) {
    let busy = false;
    const queue = [];
    const saveFn = typeof save === "function"
      ? save
      : (rows) => invoke("save_holdings", { holdings: rows });

    function drain() {
      if (busy) return;
      busy = true;
      const run = async () => {
        while (queue.length) {
          const item = queue.shift();
          try {
            const res = await item.op(getRows());
            if (!res || res.error || !Array.isArray(res.rows)) {
              item.reject(new Error(res && res.error ? res.error : "持仓提交失败"));
              continue;
            }
            if (item.save) {
              // P1：持仓尚未成功读取/确认空表时，禁止用内存里的未确认数组覆盖磁盘。
              if (typeof canSave === "function" && !canSave()) {
                item.reject(new Error("持仓尚未成功读取，已拒绝提交；请先重新读取持仓。"));
                continue;
              }
              // 断言点：测试用 fake invoke 记录这里真正送给后端的内容。
              const expectedRevision = typeof getRevision === "function" ? getRevision() : undefined;
              const nextRevision = await saveFn(res.rows, expectedRevision);
              // save 返回 undefined 表示旧协议（无 revision），保持原值不变。
              if (nextRevision !== undefined && typeof setRevision === "function") {
                setRevision(nextRevision);
              }
            }
            setRows(res.rows);
            // load_holdings_state 同时带回 revision；即使 save=false 也要更新。
            if (Object.prototype.hasOwnProperty.call(res, "revision") &&
                typeof setRevision === "function") {
              setRevision(res.revision);
            }
            if (typeof item.onChanged === "function") item.onChanged();
            item.resolve(res.rows);
            if (item.recompute) item.recompute();
          } catch (e) {
            item.reject(e);
          }
        }
        busy = false;
        // drain 期间新入队的操作重新驱动。
        if (queue.length) drain();
      };
      run();
    }

    return {
      /**
       * op(rowsNow) 返回 { rows, error?, field? }（同步或 Promise）；
       * opts: { save=true, recompute（保存成功后的回调函数，可省略）, onChanged }。
       * recompute 必须是函数：布尔值会在 resolve 之后抛 TypeError 并被吞掉，
       * 因此这里在入队前就明确拒绝，避免每次提交都静默走一次异常路径。
       */
      commit(op, opts = {}) {
        if (opts.recompute !== undefined && typeof opts.recompute !== "function") {
          return Promise.reject(new TypeError("recompute 必须是保存成功后调用的函数"));
        }
        return new Promise((resolve, reject) => {
          queue.push({
            op,
            resolve,
            reject,
            save: opts.save !== false,
            recompute: opts.recompute,
            onChanged: opts.onChanged,
          });
          drain();
        });
      },
      isBusy() {
        return busy;
      },
      pendingCount() {
        return queue.length + (busy ? 1 : 0);
      },
    };
  }

  return {
    CODE_RE,
    normalizeRow,
    validateRow,
    upsert,
    remove,
    findDuplicateCodes,
    mergeOcr,
    isDraftDirty,
    createCommitQueue,
  };
});
