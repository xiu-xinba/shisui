"use strict";

const test = require("node:test");
const assert = require("node:assert/strict");
const VG = require("../src/view-guard.js");

test("revisionGate accepts the latest request for an unchanged revision", () => {
  const gate = VG.createRevisionGate();
  const req = gate.next(7);
  assert.equal(gate.accept(req, 7), true);
});

test("revisionGate rejects a result whose revision changed before it returned", () => {
  const gate = VG.createRevisionGate();
  const req = gate.next(1); // 请求A基于 510300 的持仓版本
  assert.equal(gate.accept(req, 1), true);
  // 持仓改为 510500 → 版本号递增
  assert.equal(gate.accept(req, 2), false, "旧版本的结果不得提交");
});

test("revisionGate replays the A/B race: newer request wins regardless of return order", () => {
  const gate = VG.createRevisionGate();
  // A：持仓 v1（510300）
  const a = gate.next(1);
  // 持仓改为 v2（510500）后发起 B
  const b = gate.next(2);
  // B 先返回：基于 v2，接受
  assert.equal(gate.accept(b, 2), true);
  // A 后返回：代次已落后，无论成功失败都不得提交，也不得清空 B 的结果
  assert.equal(gate.accept(a, 2), false);
  assert.equal(gate.accept(a, 1), false);
});

test("revisionGate invalidate discards in-flight requests (view destroyed)", () => {
  const gate = VG.createRevisionGate();
  const req = gate.next(3);
  gate.invalidate();
  assert.equal(gate.accept(req, 3), false, "弹层关闭后旧请求不得回填");
  const nextReq = gate.next(3);
  assert.equal(gate.accept(nextReq, 3), true, "新请求不受影响");
});

test("revisionGate rejects null requests defensively", () => {
  const gate = VG.createRevisionGate();
  assert.equal(gate.accept(null, 1), false);
});

/* 与信号计算同语义的重放（执行 app.js 使用的生产模块，非等价实现）：
   请求 A(510300, v1) 与 B(510500, v2) 乱序——B 先成功、A 后失败，
   最终展示只能属于 v2。 */
test("end-to-end replay: stale failure cannot clear the newer successful result", () => {
  const gate = VG.createRevisionGate();
  let signals = null;

  // 请求 A：基于 v1（510300）
  const reqA = gate.next(1);
  assert.equal(gate.accept(reqA, 1), true); // 假设 A 在持仓变更前返回
  signals = [{ holding: { code: "510300" } }];

  // 持仓改为 v2（510500）→ B 发出并先成功返回
  const reqB = gate.next(2);
  assert.equal(gate.accept(reqB, 2), true);
  signals = [{ holding: { code: "510500" } }];

  // A 的失败结果晚到：守卫拒绝（既不覆盖也不清空 B）
  const staleFailure = () => {
    if (!gate.accept(reqA, 2)) return false;
    signals = null; // 仅同版本失败才允许清空
    return true;
  };
  assert.equal(staleFailure(), false);
  assert.deepEqual(signals, [{ holding: { code: "510500" } }]);
});

test("stale failure cannot clear a newer successful result", () => {
  const gate = VG.createRevisionGate();
  let signals = [{ holding: { code: "510500" } }]; // B 已成功写入
  const applyFailure = (req, currentRev) => {
    if (!gate.accept(req, currentRev)) return false; // 旧请求失败：不清空
    signals = null;
    return true;
  };
  const a = gate.next(1); // A 的代次已落后于最新
  gate.next(2); // B 发出
  assert.equal(applyFailure(a, 2), false);
  assert.deepEqual(signals, [{ holding: { code: "510500" } }]);
});


test("A3 aiResultAllowed drops late config/AI responses after holdings or signals change", () => {
  const base = { requestSeq: 3, currentSeq: 3, revAtOpen: 2, holdingsRev: 2, signalsRev: 2, sheetConnected: true };
  assert.equal(VG.aiResultAllowed(base), true);
  // 配置响应晚到：期间持仓改为 rev3
  assert.equal(VG.aiResultAllowed({ ...base, holdingsRev: 3 }), false);
  // AI 响应晚到：信号版本仍是 rev2，持仓已是 rev3
  assert.equal(VG.aiResultAllowed({ ...base, holdingsRev: 3, signalsRev: 2 }), false);
  // 弹层被关闭/替换
  assert.equal(VG.aiResultAllowed({ ...base, sheetConnected: false }), false);
  // 已有更新的 AI 请求
  assert.equal(VG.aiResultAllowed({ ...base, currentSeq: 4 }), false);
  // rev2 正常完成：允许显示/发送
  assert.equal(VG.aiResultAllowed(base), true);
});

/* ---------- W4：更新二次确认的身份比较（update-ui.js 只读纯函数） ---------- */
// update-ui.js 在加载期只写 window.*，函数体内才用 document/state；用最小 window 即可在 Node 里加载。
global.window = { ShisuiUpdateUI: undefined };
global.document = { querySelector: () => null };
require("../src/update-ui.js");
const UU = global.window.ShisuiUpdateUI;

test("updateIdentityDiffers detects version/file/size/sha changes and tolerates missing sha", () => {
  const shown = { latest: "1.4.0.8", file: "Shisui-Setup-1.4.0.8.exe", size: 100, notes: "说明" };
  const same = { version: "1.4.0.8", file: "Shisui-Setup-1.4.0.8.exe", size: 100 };
  assert.equal(UU.updateIdentityDiffers(shown, same), false, "同一份更新");
  assert.equal(UU.updateIdentityDiffers(shown, { ...same, version: "1.4.0.9" }), true, "版本变化");
  assert.equal(UU.updateIdentityDiffers(shown, { ...same, file: "other.exe" }), true, "文件变化");
  assert.equal(UU.updateIdentityDiffers(shown, { ...same, size: 200 }), true, "大小变化");
  // check_update 展示没有 sha256；只有 prepare 一侧存在时不误判。
  assert.equal(UU.updateIdentityDiffers(shown, { ...same, sha256: "abc" }), false, "单侧 sha 不参与比较");
  const withSha = { latest: "1.4.0.8", file: "x.exe", size: 100, sha256: "aaa" };
  assert.equal(UU.updateIdentityDiffers(withSha, { version: "1.4.0.8", file: "x.exe", size: 100, sha256: "bbb" }), true, "sha 变化");
  assert.equal(UU.updateIdentityDiffers(withSha, { version: "1.4.0.8", file: "x.exe", size: 100, sha256: "AAA" }), false, "sha 大小写不敏感");
  assert.equal(UU.updateIdentityDiffers(shown, { version: "" }), true, "prepare 返回空版本视为不同");
  assert.deepEqual(UU.updateIdentityOf({ latest: "1.4.0.8", file: "a.exe", size: 100 }), { version: "1.4.0.8", file: "a.exe", size: 100, sha: "" });
});

test("safeHref only allows absolute http and https links", () => {
  assert.equal(
    VG.safeHref("https://fundf10.eastmoney.com/jbgk_510300.html"),
    "https://fundf10.eastmoney.com/jbgk_510300.html",
  );
  assert.equal(VG.safeHref("http://example.com/a?b=1"), "http://example.com/a?b=1");
  assert.equal(VG.safeHref("javascript:alert(1)"), "", "javascript: 必须被拒绝");
  assert.equal(VG.safeHref("JavaScript:alert(1)"), "", "协议大小写不得绕过");
  assert.equal(VG.safeHref("  javascript:alert(1)  "), "", "前后空白不得绕过");
  assert.equal(VG.safeHref("data:text/html,<script>"), "", "data: 必须被拒绝");
  assert.equal(VG.safeHref("/relative/path"), "", "相对路径不是可外链地址");
  assert.equal(VG.safeHref(""), "");
  assert.equal(VG.safeHref(null), "");
  assert.equal(VG.safeHref(undefined), "");
});

test("safeImageSrc only allows base64 image data URLs", () => {
  const png = "data:image/png;base64,iVBORw0KGgo=";
  assert.equal(VG.safeImageSrc(png), png);
  assert.equal(VG.safeImageSrc("data:image/jpeg;base64,/9j/4AAQ"), "data:image/jpeg;base64,/9j/4AAQ");
  assert.equal(VG.safeImageSrc('data:image/png;base64,x" onerror="alert(1)'), "", "属性注入必须被拒绝");
  assert.equal(VG.safeImageSrc("javascript:alert(1)"), "");
  assert.equal(VG.safeImageSrc("https://example.com/a.png"), "", "只接受 data: 图片");
  assert.equal(VG.safeImageSrc("data:text/html;base64,PHNjcmlwdD4="), "");
  assert.equal(VG.safeImageSrc(""), "");
  assert.equal(VG.safeImageSrc(null), "");
});
