"use strict";

const test = require("node:test");
const assert = require("node:assert/strict");
const HM = require("../src/holdings-model.js");
const { makeDemoAdapter } = require("./web-adapter-sandbox.js");

test("normalizeRow trims strings, converts numbers and preserves unknown fields", () => {
  const out = HM.normalizeRow({
    code: " 510300 ",
    name: " 沪深300 ",
    cost: "3.900",
    shares: "1000",
    extra: "kept",
  });
  assert.deepEqual(out, {
    code: "510300",
    name: "沪深300",
    cost: 3.9,
    shares: 1000,
    extra: "kept",
  });
});

test("validateRow accepts a valid row and allows an empty name and negative cost", () => {
  const ok = HM.validateRow({ code: "510300", name: "", cost: -1.25, shares: 0 });
  assert.equal(ok.error, null);
  assert.equal(ok.field, null);
  assert.deepEqual(ok.row, { code: "510300", name: "", cost: -1.25, shares: 0 });
});

test("validateRow rejects a non-6-digit code", () => {
  for (const code of ["51030", "5103000", "51030A"]) {
    const res = HM.validateRow({ code, name: "", cost: 1, shares: 1 });
    assert.equal(res.error, "代码需为 6 位数字");
    assert.equal(res.field, "code");
  }
});

test("validateRow rejects negative shares", () => {
  const res = HM.validateRow({ code: "510300", name: "", cost: 1, shares: -1 });
  assert.equal(res.error, "份额需为不小于 0 的数字");
  assert.equal(res.field, "shares");
});

test("validateRow rejects non-finite cost and shares", () => {
  const nanCost = HM.validateRow({ code: "510300", name: "", cost: NaN, shares: 1 });
  assert.equal(nanCost.error, "成本价需为数字");
  assert.equal(nanCost.field, "cost");

  const infCost = HM.validateRow({ code: "510300", name: "", cost: Infinity, shares: 1 });
  assert.equal(infCost.error, "成本价需为数字");
  assert.equal(infCost.field, "cost");

  const infShares = HM.validateRow({ code: "510300", name: "", cost: 1, shares: Infinity });
  assert.equal(infShares.error, "份额需为不小于 0 的数字");
  assert.equal(infShares.field, "shares");
});

test("upsert appends without mutating the input array", () => {
  const rows = [{ code: "510300", name: "旧", cost: 1, shares: 1 }];
  const before = JSON.stringify(rows);
  const res = HM.upsert(rows, { code: " 510500 ", name: " 新 ", cost: "2", shares: "3" }, null);
  assert.equal(res.error, null);
  assert.notEqual(res.rows, rows);
  assert.deepEqual(rows, JSON.parse(before));
  assert.equal(res.rows.length, 2);
  assert.deepEqual(res.rows[1], { code: "510500", name: "新", cost: 2, shares: 3 });
  assert.equal(res.row, res.rows[1]);
});

test("upsert edits only the target index", () => {
  const rows = [
    { code: "510300", name: "甲", cost: 1, shares: 1 },
    { code: "510500", name: "乙", cost: 2, shares: 2 },
  ];
  const res = HM.upsert(rows, { code: "510300", name: "甲改", cost: 3, shares: 4 }, 0);
  assert.equal(res.error, null);
  assert.equal(res.rows.length, 2);
  assert.deepEqual(res.rows[0], { code: "510300", name: "甲改", cost: 3, shares: 4 });
  assert.deepEqual(res.rows[1], rows[1]);
  assert.deepEqual(rows[0], { code: "510300", name: "甲", cost: 1, shares: 1 });
});

test("upsert preserves unknown fields on the edited row without mutating inputs", () => {
  const original = { code: "510300", name: "甲", cost: 1, shares: 1, source: "ocr", as_of: "2026-11-16" };
  const rows = [original, { code: "510500", name: "乙", cost: 2, shares: 2 }];
  const input = { code: "510300", name: "甲改", cost: 3, shares: 4 };
  const beforeRows = JSON.stringify(rows);
  const beforeOriginal = JSON.stringify(original);
  const beforeInput = JSON.stringify(input);

  const res = HM.upsert(rows, input, 0);

  assert.equal(res.error, null);
  assert.notEqual(res.rows[0], original);
  assert.deepEqual(res.rows[0], {
    code: "510300",
    name: "甲改",
    cost: 3,
    shares: 4,
    source: "ocr",
    as_of: "2026-11-16",
  });
  assert.equal(JSON.stringify(rows), beforeRows);
  assert.equal(JSON.stringify(original), beforeOriginal);
  assert.equal(JSON.stringify(input), beforeInput);
});

test("upsert rejects a duplicate code in another row", () => {
  const rows = [
    { code: "510300", name: "甲", cost: 1, shares: 1 },
    { code: "510500", name: "乙", cost: 2, shares: 2 },
  ];
  const res = HM.upsert(rows, { code: "510500", name: "重复", cost: 3, shares: 3 }, 0);
  assert.equal(res.rows, null);
  assert.equal(res.error, "该代码已在持仓中");
  assert.equal(res.field, "code");
});

test("upsert allows editing a row when its code is unchanged", () => {
  const rows = [{ code: "510300", name: "甲", cost: 1, shares: 1 }];
  const res = HM.upsert(rows, { code: "510300", name: "甲改", cost: 2, shares: 2 }, 0);
  assert.equal(res.error, null);
  assert.deepEqual(res.rows[0], { code: "510300", name: "甲改", cost: 2, shares: 2 });
});

test("upsert rejects an out-of-range edit index", () => {
  const rows = [{ code: "510300", name: "甲", cost: 1, shares: 1 }];
  for (const index of [-1, 1, 1.5]) {
    const res = HM.upsert(rows, { code: "510300", name: "甲改", cost: 2, shares: 2 }, index);
    assert.equal(res.rows, null);
    assert.equal(res.error, "持仓位置无效");
  }
});

test("remove returns a new array and leaves the input unchanged", () => {
  const rows = [
    { code: "510300", name: "甲", cost: 1, shares: 1 },
    { code: "510500", name: "乙", cost: 2, shares: 2 },
  ];
  const res = HM.remove(rows, 1);
  assert.equal(res.error, null);
  assert.notEqual(res.rows, rows);
  assert.equal(res.rows.length, 1);
  assert.equal(res.rows[0].code, "510300");
  assert.equal(rows.length, 2);
});

test("remove rejects an invalid index", () => {
  const rows = [{ code: "510300", name: "甲", cost: 1, shares: 1 }];
  for (const index of [-1, 1, 1.5, null]) {
    const res = HM.remove(rows, index);
    assert.equal(res.rows, null);
    assert.equal(res.error, "持仓位置无效");
  }
});

test("mergeOcr counts added, updated and skipped rows without mutating inputs", () => {
  const rows = [{ code: "510300", name: "旧", cost: 1, shares: 10, extra: "keep" }];
  const preview = [
    { code: " 510300 ", name: "新", cost: "2", shares: "20", foo: "bar" },
    { code: "510500", name: "新行", cost: 3, shares: 30, note: "new" },
    { code: "ABC123", name: "坏代码", cost: 1, shares: 1 },
    { code: "510500", name: "零份额", cost: 1, shares: 0 },
    { code: "510500", name: "负份额", cost: 1, shares: -1 },
    { code: "510900", name: "非数字成本", cost: "abc", shares: 1 },
    { code: "510900", name: "无限份额", cost: 1, shares: Infinity },
    { code: "510800", name: "另一行", cost: 4, shares: 40 },
  ];
  const beforeRows = JSON.stringify(rows);
  const beforePreview = JSON.stringify(preview);
  const res = HM.mergeOcr(rows, preview);
  assert.equal(res.added, 2);
  assert.equal(res.updated, 1);
  assert.equal(res.skipped, 5);
  assert.equal(res.rows.length, 3);
  assert.equal(res.rows[0].extra, "keep");
  assert.equal(res.rows[0].foo, "bar");
  assert.equal(res.rows[0].name, "新");
  assert.equal(res.rows[1].code, "510500");
  assert.equal(res.rows[1].note, "new");
  assert.equal(JSON.stringify(rows), beforeRows);
  assert.equal(JSON.stringify(preview), beforePreview);
});

test("findDuplicateCodes identifies repeated 6-digit codes and ignores invalid codes (B-17)", () => {
  const dup = HM.findDuplicateCodes([
    { code: " 510300 ", name: "第一行" },
    { code: "510500", name: "唯一行" },
    { code: "510300", name: "第二行" },
    { code: "BAD", name: "无效1" },
    { code: "BAD", name: "无效2" },
    { code: "", name: "空行" },
  ]);
  assert.deepEqual(dup.codes, ["510300"]);
  assert.equal(dup.counts["510300"], 2);
  assert.deepEqual(Array.from(dup.indices).sort(), [0, 2]);
});

test("mergeOcr rejects duplicate valid codes in the same batch instead of silently overwriting (B-17)", () => {
  const existing = [{ code: "510800", name: "原有", cost: 1, shares: 100 }];
  const res = HM.mergeOcr(existing, [
    { code: "510300", name: "第一次", cost: 1, shares: 10 },
    { code: " 510300 ", name: "第二次", cost: 2, shares: 20 },
  ]);
  assert.equal(res.rows, null);
  assert.deepEqual(res.duplicates, ["510300"]);
  assert.match(res.error, /重复证券代码.*510300/);
  assert.equal(res.added, 0);
  assert.equal(res.updated, 0);
});

test("mergeOcr treats null or empty cost as invalid and skips the row", () => {
  // OCR 行的「未识别」字段是 null；绝不能被当成 0 合并进持仓。
  const rows = [{ code: "510300", name: "旧", cost: 1, shares: 10 }];
  const preview = [
    { code: "510300", name: "缺成本", cost: null, shares: 20 },
    { code: "510800", name: "空成本", cost: "", shares: 20 },
    { code: "510900", name: "缺份额", cost: 2, shares: null },
    { code: "510300", name: "零份额", cost: 2, shares: 0 },
  ];
  const res = HM.mergeOcr(rows, preview);
  assert.equal(res.updated, 0);
  assert.equal(res.added, 0);
  assert.equal(res.skipped, 4);
  assert.equal(res.rows.length, 1);
  assert.equal(res.rows[0].cost, 1);
  assert.equal(res.rows[0].shares, 10);
});

test("normalizeRow maps null or empty numbers to NaN instead of 0", () => {
  const row = HM.normalizeRow({ code: "510300", name: "", cost: null, shares: "" });
  assert.ok(Number.isNaN(row.cost));
  assert.ok(Number.isNaN(row.shares));
});

test("validateRow rejects a missing cost instead of treating it as zero", () => {
  const res = HM.validateRow({ code: "510300", name: "", cost: "", shares: 1 });
  assert.equal(res.error, "成本价需为数字");
  assert.equal(res.field, "cost");
});

test("mergeOcr preserves source and as_of from imported rows", () => {
  const rows = [{ code: "510300", name: "旧", cost: 1, shares: 1 }];
  const preview = [
    {
      code: "510300",
      name: "新",
      cost: 2,
      shares: 2,
      source: "table.xls",
      as_of: "2026-11-18",
    },
  ];
  const res = HM.mergeOcr(rows, preview);
  assert.equal(res.updated, 1);
  assert.equal(res.rows[0].source, "table.xls");
  assert.equal(res.rows[0].as_of, "2026-11-18");
});

test("mergeOcr keeps existing source and as_of when OCR rows omit them", () => {
  const rows = [
    {
      code: "510300",
      name: "旧",
      cost: 1,
      shares: 1,
      source: "table.xls",
      as_of: "2026-11-18",
    },
  ];
  const preview = [{ code: "510300", name: "新", cost: 2, shares: 2 }];
  const res = HM.mergeOcr(rows, preview);
  assert.equal(res.updated, 1);
  assert.equal(res.rows[0].name, "新");
  assert.equal(res.rows[0].source, "table.xls");
  assert.equal(res.rows[0].as_of, "2026-11-18");
});

test("isDraftDirty ignores whitespace-only differences", () => {
  const original = { code: "510300", name: "沪深300", cost: "3.900", shares: "1000" };
  const draft = { code: " 510300 ", name: "沪深300 ", cost: " 3.900", shares: "1000 " };
  assert.equal(HM.isDraftDirty(original, draft), false);
});

test("isDraftDirty detects a change in any of the four fields", () => {
  const original = { code: "510300", name: "沪深300", cost: "3.900", shares: "1000" };
  const changed = [
    { code: "510500" },
    { name: "沪深300ETF" },
    { cost: "3.901" },
    { shares: "1200" },
  ];
  for (const patch of changed) {
    assert.equal(HM.isDraftDirty(original, { ...original, ...patch }), true);
  }
});

test("isDraftDirty treats null and empty objects as clean", () => {
  assert.equal(HM.isDraftDirty(null, null), false);
  assert.equal(HM.isDraftDirty({}, {}), false);
  assert.equal(HM.isDraftDirty(undefined, {}), false);
  assert.equal(HM.isDraftDirty({ code: "510300" }, { code: "510300" }), false);
});

test("isDraftDirty treats a missing field as an empty string", () => {
  // 原值非空、草稿缺失 -> 视为改动
  assert.equal(HM.isDraftDirty({ code: "510300" }, {}), true);
  // 双方都缺失 -> 干净
  assert.equal(HM.isDraftDirty({}, { code: "" }), false);
});

test("isDraftDirty does not mutate its inputs", () => {
  const original = { code: " 510300 ", name: " 沪深300 ", cost: " 3.900", shares: " 1000 " };
  const draft = { code: "510301", name: "新", cost: "4", shares: "1" };
  const beforeOriginal = JSON.stringify(original);
  const beforeDraft = JSON.stringify(draft);
  assert.equal(HM.isDraftDirty(original, draft), true);
  assert.equal(JSON.stringify(original), beforeOriginal);
  assert.equal(JSON.stringify(draft), beforeDraft);
});

/* ---------- A2：提交队列（生产函数 createCommitQueue） ---------- */

/** 可控时钟/promise 的假 invoke：记录每次 save_holdings 的实际载荷。 */
function fakeInvoke(options = {}) {
  const calls = [];
  const invoke = async (cmd, args) => {
    calls.push({ cmd, args });
    if (options.fail) throw new Error(options.failMessage || "磁盘写入失败");
    if (options.delayMs) await new Promise((r) => setTimeout(r, options.delayMs));
    return "ok";
  };
  return { invoke, calls };
}

test("commitQueue serializes ops and asserts the exact save_holdings payload", async () => {
  const { invoke, calls } = fakeInvoke();
  let rows = [{ code: "510300", name: "甲", cost: 1, shares: 1 }];
  const q = HM.createCommitQueue({
    invoke,
    getRows: () => rows,
    setRows: (next) => { rows = next; },
  });

  const merged = await q.commit((rowsNow) => HM.mergeOcr(rowsNow, [
    { code: "510500", name: "乙", cost: 2, shares: 2 },
  ]));

  assert.equal(merged.length, 2);
  // A2 断言点：真正发给后端的是合并后的完整持仓数组（含冻结预览内容）。
  assert.equal(calls.length, 1);
  assert.equal(calls[0].cmd, "save_holdings");
  assert.deepEqual(calls[0].args, { holdings: [
    { code: "510300", name: "甲", cost: 1, shares: 1 },
    { code: "510500", name: "乙", cost: 2, shares: 2 },
  ] });
  assert.deepEqual(rows, calls[0].args.holdings);
});

test("commitQueue replays A-suspended then B-confirmed against the latest rows", async () => {
  // 重放任务书场景：A 操作挂起期间用户又确认了 B；B 出队时读到的
  // rows 已包含 A 的结果，最终磁盘内容是 A+B，而不是 B 覆盖 A。
  const { invoke, calls } = fakeInvoke({ delayMs: 5 });
  let rows = [];
  const q = HM.createCommitQueue({
    invoke,
    getRows: () => rows,
    setRows: (next) => { rows = next; },
  });

  const a = q.commit((rowsNow) => HM.mergeOcr(rowsNow, [
    { code: "510300", name: "甲", cost: 1, shares: 1 },
  ]));
  const b = q.commit((rowsNow) => HM.mergeOcr(rowsNow, [
    { code: "510500", name: "乙", cost: 2, shares: 2 },
  ]));
  await Promise.all([a, b]);

  assert.equal(calls.length, 2);
  assert.deepEqual(calls[0].args.holdings, [{ code: "510300", name: "甲", cost: 1, shares: 1 }]);
  assert.deepEqual(calls[1].args.holdings, [
    { code: "510300", name: "甲", cost: 1, shares: 1 },
    { code: "510500", name: "乙", cost: 2, shares: 2 },
  ]);
  assert.equal(rows.length, 2);
});

test("commitQueue keeps rows unchanged when save fails and still runs later ops", async () => {
  let fail = true;
  const { invoke, calls } = fakeInvoke();
  const original = [{ code: "510300", name: "甲", cost: 1, shares: 1 }];
  let rows = original.map((r) => ({ ...r }));
  const q = HM.createCommitQueue({
    invoke: async (cmd, args) => {
      calls.push({ cmd, args });
      if (fail) throw new Error("磁盘写入失败");
      return "ok";
    },
    getRows: () => rows,
    setRows: (next) => { rows = next; },
  });

  await assert.rejects(
    () => q.commit((rowsNow) => HM.mergeOcr(rowsNow, [
      { code: "510500", name: "乙", cost: 2, shares: 2 },
    ])),
    /磁盘写入失败/,
  );
  // 失败：内存与磁盘语义都不变（setRows 未被调用）。
  assert.deepEqual(rows, original);
  assert.equal(calls.length, 1);

  fail = false;
  const saved = await q.commit((rowsNow) => HM.mergeOcr(rowsNow, [
    { code: "510500", name: "乙", cost: 2, shares: 2 },
  ]));
  assert.equal(saved.length, 2);
  assert.equal(rows.length, 2);
  assert.equal(calls.length, 2);
});

test("commitQueue validate errors reject without touching save_holdings", async () => {
  const { invoke, calls } = fakeInvoke();
  let rows = [{ code: "510300", name: "甲", cost: 1, shares: 1 }];
  const q = HM.createCommitQueue({
    invoke,
    getRows: () => rows,
    setRows: (next) => { rows = next; },
  });

  await assert.rejects(
    () => q.commit((rowsNow) => HM.upsert(rowsNow, {
      code: "510300", name: "重复代码", cost: 2, shares: 2,
    }, null)),
    /该代码已在持仓中/,
  );
  assert.equal(calls.length, 0, "校验失败不得调用 save_holdings");
  assert.equal(rows.length, 1);
});

test("P1 持仓未成功读取时拒绝保存，不用空数组覆盖磁盘", async () => {
  const calls = [];
  let rows = [];
  let ready = false;
  const q = HM.createCommitQueue({
    invoke: async (cmd, args) => { calls.push({ cmd, args }); },
    getRows: () => rows,
    setRows: (next) => { rows = next; },
    canSave: () => ready,
  });
  await assert.rejects(
    q.commit(() => ({ rows: [{ code: "510300", name: "甲", cost: 3, shares: 100 }] })),
    /尚未成功读取/
  );
  assert.equal(calls.length, 0, "未确认加载时不得调用 save_holdings");
  assert.deepEqual(rows, []);
  ready = true;
  await q.commit(() => ({ rows: [{ code: "510300", name: "甲", cost: 3, shares: 100 }] }));
  assert.equal(calls.length, 1);
  assert.equal(calls[0].cmd, "save_holdings");
  assert.equal(calls[0].args.holdings.length, 1);
});
test("commitQueue isBusy and pendingCount reflect the in-flight op", async () => {
  let release;
  const gate = new Promise((r) => { release = r; });
  const calls = [];
  let rows = [];
  const q = HM.createCommitQueue({
    invoke: async (cmd, args) => { calls.push({ cmd, args }); await gate; return "ok"; },
    getRows: () => rows,
    setRows: (next) => { rows = next; },
  });

  const p = q.commit((rowsNow) => HM.mergeOcr(rowsNow, [
    { code: "510300", name: "甲", cost: 1, shares: 1 },
  ]));
  assert.equal(q.isBusy(), true);
  assert.ok(q.pendingCount() >= 1);
  release();
  await p;
  assert.equal(q.isBusy(), false);
  assert.equal(q.pendingCount(), 0);
});


test("B1 whitespace-only cost/shares are missing, not zero", () => {
  for (const value of ["   ", "\t", "\n "]) {
    const cost = HM.validateRow({ code: "510300", name: "", cost: value, shares: 1000 });
    assert.equal(cost.error, "成本价需为数字", "纯空格成本必须提示必填");
    const shares = HM.validateRow({ code: "510300", name: "", cost: 1, shares: value });
    assert.equal(shares.error, "份额需为不小于 0 的数字", "纯空格份额必须提示必填");
  }
});

test("B1 zero and finite negative cost are faithfully preserved", () => {
  const zero = HM.validateRow({ code: "510300", name: "", cost: "0", shares: "1000" });
  assert.equal(zero.error, null);
  assert.equal(zero.row.cost, 0);
  const negative = HM.validateRow({ code: "510300", name: "", cost: "-1.25", shares: "1000" });
  assert.equal(negative.error, null);
  assert.equal(negative.row.cost, -1.25);
  assert.equal(negative.row.shares, 1000);
});

test("B1 ambiguous OCR row cannot overwrite an existing holding", () => {
  const rows = [{ code: "510300", name: "沪深300ETF", cost: 3.9, shares: 1000 }];
  // 18/1000 均无法确定栏位 → 预览行 cost/shares 为 null，mergeOcr 必须跳过。
  const merged = HM.mergeOcr(rows, [
    { code: "510300", name: "沪深300ETF", cost: null, shares: null, requires_manual_review: true },
  ]);
  assert.equal(merged.added, 0);
  assert.equal(merged.updated, 0);
  assert.equal(merged.skipped, 1);
  assert.deepEqual(merged.rows, rows);
});


test("A2 replay: A save pending, B confirmed, preview changed to C — disk is A+B with B source", async () => {
  let rows = [];
  const calls = [];
  let releaseA;
  const aGate = new Promise((resolve) => { releaseA = resolve; });
  let first = true;
  const invoke = async (cmd, args) => {
    calls.push({ cmd, args });
    if (first) {
      first = false;
      await aGate; // A 的 save_holdings 挂起
    }
    return "ok";
  };
  const q = HM.createCommitQueue({
    invoke,
    getRows: () => rows,
    setRows: (next) => { rows = next; },
  });
  const frozenA = [{ code: "510300", name: "A", cost: 1, shares: 100, source: "A.xls", as_of: "2026-11-10" }];
  const frozenB = [{ code: "510500", name: "B", cost: 2, shares: 200, source: "B.xls", as_of: "2026-11-18" }];
  const a = q.commit((rowsNow) => HM.mergeOcr(rowsNow, frozenA));
  const b = q.commit((rowsNow) => HM.mergeOcr(rowsNow, frozenB));
  // 用户未确认 C，只改了预览；不得进入落盘。
  const previewC = [{ code: "510880", name: "C", cost: 3, shares: 300, source: "C.xls", as_of: "2026-11-19" }];
  assert.equal(previewC.length, 1);
  releaseA();
  await Promise.all([a, b]);
  assert.deepEqual(rows.map((r) => r.code).sort(), ["510300", "510500"]);
  assert.ok(!rows.some((r) => r.code === "510880"), "未确认的 C 不得落盘");
  const savedB = rows.find((r) => r.code === "510500");
  assert.equal(savedB.source, "B.xls");
  assert.equal(savedB.as_of, "2026-11-18");
  assert.equal(calls.length, 2);
});

test("B1 OCR manual review gates merge until confirmed", () => {
  const rows = [{ code: "510300", name: "旧", cost: 3.9, shares: 1000 }];
  const unreviewed = [{
    code: "510300", name: "沪深300ETF", cost: 3.9, shares: 1000,
    requires_manual_review: true, reviewed: false,
  }];
  const skipped = HM.mergeOcr(rows, unreviewed);
  assert.equal(skipped.updated, 0);
  assert.equal(skipped.skipped, 1);
  assert.equal(rows[0].name, "旧");

  const reviewed = [{ ...unreviewed[0], reviewed: true }];
  const merged = HM.mergeOcr(rows, reviewed);
  assert.equal(merged.updated, 1);
  assert.equal(merged.rows[0].name, "沪深300ETF");
});

/* ---------- Audit A-2：持仓 revision 与跨窗口冲突 ---------- */

test("checked queue passes expected revision and advances it only after save succeeds", async () => {
  let rows = [{ code: "510300", name: "甲", cost: 1, shares: 100 }];
  let revision = "sha256:r1";
  const saves = [];
  const q = HM.createCommitQueue({
    getRows: () => rows,
    setRows: (next) => { rows = next; },
    getRevision: () => revision,
    setRevision: (next) => { revision = next; },
    save: async (next, expected) => {
      saves.push({ rows: next, expected });
      return "sha256:r2";
    },
  });

  await q.commit((rowsNow) => HM.mergeOcr(rowsNow, [
    { code: "510500", name: "乙", cost: 2, shares: 200 },
  ]));

  assert.equal(saves.length, 1);
  assert.equal(saves[0].expected, "sha256:r1");
  assert.equal(saves[0].rows.length, 2);
  assert.equal(revision, "sha256:r2", "成功后必须写回后端返回的 revision");
  assert.equal(rows.length, 2);
});

test("load result revision is stored even when save=false", async () => {
  let rows = [];
  let revision = null;
  const q = HM.createCommitQueue({
    getRows: () => rows,
    setRows: (next) => { rows = next; },
    getRevision: () => revision,
    setRevision: (next) => { revision = next; },
  });

  await q.commit(() => ({
    rows: [{ code: "510300", name: "甲", cost: 1, shares: 100 }],
    revision: "sha256:loaded",
  }), { save: false });

  assert.equal(revision, "sha256:loaded");
  assert.equal(rows.length, 1);
});

test("HOLDINGS_CONFLICT rejects without changing rows or revision", async () => {
  const original = [{ code: "510300", name: "甲", cost: 1, shares: 100 }];
  let rows = original.map((r) => ({ ...r }));
  const before = JSON.stringify(rows);
  let revision = "sha256:r1";
  const q = HM.createCommitQueue({
    getRows: () => rows,
    setRows: (next) => { rows = next; },
    getRevision: () => revision,
    setRevision: (next) => { revision = next; },
    save: async () => {
      throw new Error("HOLDINGS_CONFLICT: 持仓已在另一个窗口更新，请重新读取后再提交");
    },
  });

  await assert.rejects(
    q.commit((rowsNow) => HM.mergeOcr(rowsNow, [
      { code: "510500", name: "乙", cost: 2, shares: 200 },
    ])),
    /HOLDINGS_CONFLICT/,
  );
  assert.equal(JSON.stringify(rows), before, "冲突时内存 rows 不得改变");
  assert.equal(revision, "sha256:r1", "冲突时 revision 不得前进");
});

test("two tabs loaded at the same revision: stale second submit conflicts and keeps first tab's write", async () => {
  const seed = [{ code: "510300", name: "甲", cost: 1, shares: 100 }];
  let stored = seed.map((r) => ({ ...r }));
  let storedRevision = "sha256:r1";
  let seq = 1;

  const makeTab = () => {
    let rows = seed.map((r) => ({ ...r }));
    let revision = "sha256:r1";
    const q = HM.createCommitQueue({
      getRows: () => rows,
      setRows: (next) => { rows = next; },
      getRevision: () => revision,
      setRevision: (next) => { revision = next; },
      save: async (next, expected) => {
        if (expected !== storedRevision) {
          throw new Error("HOLDINGS_CONFLICT: 持仓已在另一个窗口更新，请重新读取后再提交");
        }
        stored = next;
        seq += 1;
        storedRevision = "sha256:r" + seq;
        return storedRevision;
      },
    });
    return { q, rows: () => rows, revision: () => revision };
  };

  const tabA = makeTab();
  const tabB = makeTab();
  await tabA.q.commit((rowsNow) => HM.mergeOcr(rowsNow, [
    { code: "510500", name: "乙", cost: 2, shares: 200 },
  ]));
  const beforeB = JSON.stringify(tabB.rows());
  await assert.rejects(
    tabB.q.commit((rowsNow) => HM.mergeOcr(rowsNow, [
      { code: "510880", name: "丙", cost: 3, shares: 300 },
    ])),
    /HOLDINGS_CONFLICT/,
  );

  assert.equal(JSON.stringify(tabB.rows()), beforeB, "冲突标签页的 rows 不得改变");
  assert.equal(tabB.revision(), "sha256:r1", "冲突标签页必须重新读取才能获得新 revision");
  assert.deepEqual(stored.map((r) => r.code).sort(), ["510300", "510500"],
    "第二个标签页不得覆盖第一个标签页的写入");
});

/* ---------- 1.4.0.1 修复：演示适配器 save_holdings_checked 的 check-then-write 竞态 ---------- */

test("demo save_holdings_checked: two concurrent saves from the same revision — exactly one wins", async () => {
  const demo = makeDemoAdapter();
  const initial = await demo.invoke("load_holdings_state");
  const base = initial.revision;
  assert.ok(typeof base === "string" && base.length > 0, "需要初始 revision");
  const rowsA = [{ code: "510300", name: "沪深300ETF", cost: 3.9, shares: 1000 }];
  const rowsB = [{ code: "159915", name: "创业板ETF", cost: 2.1, shares: 500 }];
  const results = await Promise.allSettled([
    demo.invoke("save_holdings_checked", { holdings: rowsA, expected_revision: base }),
    demo.invoke("save_holdings_checked", { holdings: rowsB, expected_revision: base }),
  ]);
  const fulfilled = results.filter((r) => r.status === "fulfilled");
  const rejected = results.filter((r) => r.status === "rejected");
  assert.equal(fulfilled.length, 1, "并发同基线恰好一个成功");
  assert.equal(rejected.length, 1, "并发同基线恰好一个冲突");
  assert.ok(String(rejected[0].reason).startsWith("HOLDINGS_CONFLICT:"), String(rejected[0].reason));
  const state = await demo.invoke("load_holdings_state");
  assert.equal(state.holdings.length, 1, "存储里只有胜者的数据（未被后到者覆盖）");
  const winner = state.holdings[0].code;
  assert.ok(winner === "510300" || winner === "159915", winner);
  assert.notEqual(state.revision, base, "成功后 revision 必须前进");
  // 失败方草稿（调用方持有的 rows 数组）不得被清空或改写。
  const loserRows = winner === "510300" ? rowsB : rowsA;
  assert.equal(loserRows.length, 1, "失败方草稿不丢");
  assert.equal(loserRows[0].code, winner === "510300" ? "159915" : "510300");
});

test("demo save_holdings_checked: fresh revision still saves; stale revision never overwrites", async () => {
  const demo = makeDemoAdapter();
  const initial = await demo.invoke("load_holdings_state");
  const first = await demo.invoke("save_holdings_checked", {
    holdings: [{ code: "510300", name: "甲", cost: 1, shares: 100 }],
    expected_revision: initial.revision,
  });
  assert.ok(first.revision && first.revision !== initial.revision);
  const second = await demo.invoke("save_holdings_checked", {
    holdings: [{ code: "510500", name: "乙", cost: 2, shares: 200 }],
    expected_revision: first.revision,
  });
  assert.ok(second.revision && second.revision !== first.revision, "顺序保存可继续");
  let state = await demo.invoke("load_holdings_state");
  assert.equal(state.holdings[0].code, "510500");
  // 用旧 revision 再写：冲突且不落盘。
  await assert.rejects(
    () => demo.invoke("save_holdings_checked", {
      holdings: [{ code: "000001", name: "丙", cost: 3, shares: 300 }],
      expected_revision: first.revision,
    }),
    (e) => String(e).startsWith("HOLDINGS_CONFLICT:"),
  );
  state = await demo.invoke("load_holdings_state");
  assert.equal(state.holdings[0].code, "510500", "旧 revision 不得覆盖");
});


test("demo save runs inside navigator.locks so cross-tab saves are serialized", async () => {
  const demo = makeDemoAdapter();
  const calls = [];
  let chain = Promise.resolve();
  let inCritical = 0;
  let maxConcurrent = 0;
  const previousNavigator = globalThis.window.navigator;
  globalThis.window.navigator = {
    locks: {
      request: (name, callback) => {
        calls.push(name);
        const run = chain.then(async () => {
          inCritical += 1;
          maxConcurrent = Math.max(maxConcurrent, inCritical);
          try {
            return await callback();
          } finally {
            inCritical -= 1;
          }
        });
        chain = run.then(() => {}, () => {});
        return run;
      },
    },
  };
  try {
    const base = (await demo.invoke("load_holdings_state")).revision;
    const rowsA = [{ code: "510300", name: "甲", cost: 1, shares: 100 }];
    const rowsB = [{ code: "159915", name: "乙", cost: 2, shares: 200 }];
    const results = await Promise.allSettled([
      demo.invoke("save_holdings_checked", { holdings: rowsA, expected_revision: base }),
      demo.invoke("save_holdings_checked", { holdings: rowsB, expected_revision: base }),
    ]);
    assert.equal(calls.length, 3, "读取与两次保存都必须经过 navigator.locks");
    assert.equal(new Set(calls).size, 1, "读取与两次保存必须使用同一把锁名");
    assert.equal(maxConcurrent, 1, "临界区不得并发");
    assert.equal(results.filter((r) => r.status === "fulfilled").length, 1, "恰好一个成功");
    assert.equal(results.filter((r) => r.status === "rejected").length, 1, "恰好一个冲突");
  } finally {
    globalThis.window.navigator = previousNavigator;
  }
});

test("demo save still works when navigator.locks is unavailable", async () => {
  const demo = makeDemoAdapter();
  const previousNavigator = globalThis.window.navigator;
  globalThis.window.navigator = undefined;
  try {
    const base = (await demo.invoke("load_holdings_state")).revision;
    const saved = await demo.invoke("save_holdings_checked", {
      holdings: [{ code: "510300", name: "甲", cost: 1, shares: 100 }],
      expected_revision: base,
    });
    assert.ok(saved.revision && saved.revision !== base, "无锁环境仍应可保存");
  } finally {
    globalThis.window.navigator = previousNavigator;
  }
});

test("commitQueue rejects a non-function recompute instead of failing silently after resolve", async () => {
  const { invoke } = fakeInvoke();
  let rows = [];
  const q = HM.createCommitQueue({
    invoke,
    getRows: () => rows,
    setRows: (next) => { rows = next; },
  });

  await assert.rejects(
    () => q.commit((rowsNow) => ({ rows: rowsNow }), { recompute: true }),
    (e) => /recompute/.test(String((e && e.message) || e)),
  );
  // 队列未被污染：后续操作仍可执行。
  const out = await q.commit((rowsNow) => ({ rows: rowsNow }));
  assert.deepEqual(out, []);
});

test("commitQueue runs a recompute callback after a successful save", async () => {
  const { invoke } = fakeInvoke();
  let rows = [];
  let called = 0;
  const q = HM.createCommitQueue({
    invoke,
    getRows: () => rows,
    setRows: (next) => { rows = next; },
  });

  await q.commit((rowsNow) => ({ rows: rowsNow }), {
    recompute: () => { called += 1; },
  });
  assert.equal(called, 1, "保存成功后必须调用 recompute 回调");
});
