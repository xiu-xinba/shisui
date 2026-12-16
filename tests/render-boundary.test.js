"use strict";
const test = require("node:test");
const assert = require("node:assert/strict");
const VG = require("../src/view-guard.js");

/* T3: 渲染边界纯谓词（view-guard.js 与 app.js 共用）。 */
test("render boundary: canRedrawReadOnly only allows clean flagged read-only containers", () => {
  const clean = { markedReadOnly: true, markedForm: false, containsForm: false, containsEditable: false, activeInside: false };
  assert.equal(VG.canRedrawReadOnly(clean), true);
  for (const key of ["markedForm", "containsForm", "containsEditable", "activeInside"]) {
    assert.equal(VG.canRedrawReadOnly({ ...clean, [key]: true }), false, `${key} 为 true 时必须拒绝重绘`);
  }
  assert.equal(VG.canRedrawReadOnly({ ...clean, markedReadOnly: false }), false, "未标记只读的容器不得被后台重绘");
  assert.equal(VG.canRedrawReadOnly(null), false);
  assert.equal(VG.canRedrawReadOnly(undefined), false);
});

test("render boundary: canRedrawEditor preserves dirty/active editor unless explicitly forced", () => {
  assert.equal(VG.canRedrawEditor({ force: false, dirty: false, activeInside: false }), true, "干净且非活动可重建");
  assert.equal(VG.canRedrawEditor({ force: false, dirty: true, activeInside: false }), false, "有未保存草稿不得被后台/只读刷新覆盖");
  assert.equal(VG.canRedrawEditor({ force: false, dirty: false, activeInside: true }), false, "焦点仍在编辑区时不得重建");
  assert.equal(VG.canRedrawEditor({ force: true, dirty: true, activeInside: true }), true, "显式确认放弃/保存后允许强制回显磁盘值");
  assert.equal(VG.canRedrawEditor(null), false);
});
