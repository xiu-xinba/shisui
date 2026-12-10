# S7–S9 数据修复 + 2026-12-11 复检修复 实施计划

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:test-driven-development per task (每步先写失败测试 → 验证失败 → 最小实现 → 验证通过 → 提交).

**Goal:** 清空 `docs/PLAN.md` §11.2 剩余 P1（P1-01/02/05/06/07/09），并修复 2026-12-11 只读审查中已逐条复核成立的问题。

**Architecture:** 保持现有模块边界不变。S7a/S8/S9 只改 `src-tauri/**`；S7b 与前端复检项只改 `src/**`；安装器/CI 复检项只改 `installer/**` 与 `.github/**`。不新增依赖（`windows 0.62` 的 `Win32_System_Threading` 已在 features 内，`sha2` 已在依赖内）。

**Tech Stack:** Rust 2021 / Tauri 2 / hyper 1.12 / windows 0.62；前端原生 JS（无构建）+ `node:test`。

**Spec:** `docs/PLAN.md` §11.2/§11.3；2026-12-11 只读审查报告（本会话）。

## Global Constraints

- 不改已合并 UI 语义（evidence-ledger Batch 1–3，`683d0cd`）。
- 不读写真实 `%APPDATA%\ashare-quant`；不读写真实 `E:\Shisui` 实例。
- **不 push、不升版本（`installer/version.4th` 保持 `7`）、不发布、不建 tag。**
- 每项独立提交；先写复现/反例测试再改实现；每批结束跑 `scripts/test.ps1`。
- 回报必须含：提交 SHA、改动文件、测试命令与结果、真实入口验证、`NOT_RUN`。

---

## 基线（已核实）

- HEAD `683d0cd`，工作树干净，领先 `origin/main` 43；`scripts/test.ps1` → exit 0 / `TEST_OK`。
- 版本 1.4.0 + `version.4th=7` = 1.4.0.7（与已发布一致）。
- 复检结论（对 `683d0cd` 逐条复核）：H1/H2/H3/H4/H5/M2/M3/M4/M7/M11 仍成立；`UX-CONTRACT.md`/`DESIGN.md` 的罗盘缺漏已由 UI 批次修复，README 仍缺 `--serve`、快捷键仍写 `Enter`。

---

### Task 1: S7a-1 serve 数据目录单实例锁

**Files:**
- Modify: `src-tauri/src/core/store.rs`（新增锁获取函数与持有句柄）
- Modify: `src-tauri/src/serve.rs:667-686`（`resolve_data_dir` 之后获取锁）
- Test: `src-tauri/src/core/store.rs` 内 `#[cfg(test)]`

**Interfaces:**
- Produces: `pub fn acquire_serve_data_dir_lock(dir: &Path) -> Result<(), String>`；失败错误前缀 `SERVE_DATA_DIR_IN_USE`。
- 锁名：`Local\ShisuiServe-<sha256(canonical dir) 前 32 hex>`，用 `CreateMutexW` + `WaitForSingleObject(0)`；句柄存入 `static SERVE_LOCK: OnceLock<MutexHandle>`，进程存活期间不关闭（崩溃由 OS 释放，无陈旧锁）。

- [x] **Step 1: 写失败测试**
```rust
#[test]
fn serve_data_dir_lock_rejects_second_holder() {
    let dir = temp_dir("serve-lock");
    let first = acquire_serve_data_dir_lock(&dir).expect("首次加锁应成功");
    let other = acquire_serve_data_dir_lock(&dir);
    assert!(other.is_err(), "同一目录第二次加锁必须失败");
    assert!(other.unwrap_err().starts_with("SERVE_DATA_DIR_IN_USE"));
    drop(first);
}

#[test]
fn serve_data_dir_lock_allows_distinct_dirs() { /* 两个不同目录各自加锁成功 */ }
```
- [x] **Step 2: 运行确认失败**（`cargo test --offline serve_data_dir_lock` → 编译错误/未定义）
- [x] **Step 3: 最小实现**（`CreateMutexW`/`WaitForSingleObject`/`ReleaseMutex`，非 Windows 用 `#[cfg(not(windows))]` 返回 Ok）
- [x] **Step 4: 运行确认通过**
- [x] **Step 5: 接入 `serve.rs` 并提交** `fix(serve): hold a single-instance lock on the serve data dir`

---

### Task 2: S7a-2 pick_image 引用保留契约（P1-02 软件侧）

**Files:**
- Modify: `src-tauri/src/main.rs:745-764`（`copy_preview_image` 增加 `keep: Option<&Path>`）
- Modify: `src-tauri/src/main.rs:766-790`（`pick_image` 增加 `keep: Option<String>` 参数）
- Test: `src-tauri/src/main.rs` 内 `#[cfg(test)]`

**Interfaces:**
- Produces: `pick_image(app, keep: Option<String>)`；`copy_preview_image(source, preview_dir, keep: Option<&Path>)`。
- 语义：`keep` 指向的预览图在 `cleanup_old_previews` 中始终受保护，不被后续批次淘汰；`keep` 必须是 `preview_dir` 内本程序生成的预览（`is_generated_preview`），否则忽略。

- [x] **Step 1: 写失败测试**
```rust
#[test]
fn keep_reference_survives_newer_batches() {
    // 连续生成 PREVIEW_RETAIN+3 个预览，keep 指向最早的 current 批次
    // 断言：keep 仍存在；未 keep 的旧预览被清理
}

#[test]
fn keep_reference_outside_preview_dir_is_ignored() { /* 不接受目录外路径 */ }
```
- [x] **Step 2: 运行确认失败**
- [x] **Step 3: 最小实现**（把 `keep` 并入 `protected` 列表，先 canonicalize + `starts_with(preview_dir)` + `is_generated_preview`）
- [x] **Step 4: 运行确认通过**（含既有 preview 测试不回归）
- [x] **Step 5: 提交** `fix(ocr): keep the current preview batch when cleaning old previews`

---

### Task 3: S7b 网页：navigator.locks 串行化 + pick_image 传当前路径

**Files:**
- Modify: `src/web-adapter.js:160-180`（`saveHoldingsChecked` 串行化）
- Modify: `src/app.js`（`pick_image` 调用处传 `keep: state.ocr.path`）
- Test: `tests/web-adapter-sandbox.js` + 新增 `tests/web-adapter-locks.test.js`

**Interfaces:**
- Produces: `saveHoldingsChecked` 在 `navigator.locks` 可用时以 `navigator.locks.request("shisui.web.holdings", …)` 包裹「读 raw → 校验 revision → 重读 → 写」整段；不可用时保持现有行为（不引入新失败）。

- [x] **Step 1: 写失败测试**（注入 fake `navigator.locks`，断言两个并发 save 被串行化：后者读到前者写入后的 revision 并报 `HOLDINGS_CONFLICT`，而不是双双成功）
- [x] **Step 2: 运行确认失败**
- [x] **Step 3: 最小实现**（锁内不再有跨 await 的校验窗口；`navigator.locks` 缺失时直通）
- [x] **Step 4: 运行确认通过**（既有 web-adapter 测试不回归）
- [x] **Step 5: 提交** `fix(web): serialize demo holdings saves across tabs`

---

### Task 4: S8-1 P1-05 缓存目标日 / ETF 目标日 / 最小历史 / 盘中截断（含复检 H2、H3）

**Files:**
- Modify: `src-tauri/src/core/data.rs:370-412`（目标日与完整性判定）
- Modify: `src-tauri/src/core/data.rs:429-486`（`run_kline_chain_at`）
- Modify: `src-tauri/src/core/data.rs:3083-3110`（`sina_kline_with` 缓存命中校验与 ETF 目标日）
- Modify: `src-tauri/src/core/data.rs:1042-1064`（新增带缓存命中校验的读取）
- Test: `src-tauri/src/core/data.rs` 内 `#[cfg(test)]`

**Interfaces:**
- Produces:
  - `const MIN_KLINE_HISTORY: usize = 200;`
  - `fn prepare_kline(points: Vec<IndexPoint>, target: Option<NaiveDate>) -> (Vec<IndexPoint>, Option<String>)`：先丢弃 `date > target` 的行（盘中未完成 K 线），再判定完整性。
  - `fn cached_json_in_validated<T>(dir, key, fetch, bypass_today, accept: impl Fn(&T) -> bool)`；`cached_json_in` 委托给它（`accept = |_| true`）。
- 语义变更（需在报告中标明）：
  - `latest > target` 不再判 `lagging`；改为**截断**到 ≤ target，使序列末行恒为完整收盘价。
  - ETF（`DatasetId::EtfDaily`）也计算目标日并做完整性判定（关闭 H3）。
  - 源序列行数 `< min(datalen, MIN_KLINE_HISTORY)` 视为不完整，继续尝试备源（关闭「单行非空即止」）。
  - 当日缓存命中但（截断后）不完整 → 重新抓取；抓取失败才回退缓存并标 stale（关闭「盘中不完整序列留一整天」）。
- 已知残余：主源 ≥200 行但 < datalen 时仍可能挡住更长备源；记为 `NOT_FULLY_CLOSED`。

- [x] **Step 1: 写失败测试**（4 条：盘中截断不判 lagging；ETF 走完整性判定；短序列不挡备源；不完整缓存命中触发重抓）
- [x] **Step 2: 运行确认失败**
- [x] **Step 3: 最小实现**
- [x] **Step 4: 运行确认通过**（既有 419 Rust 测试不回归；重点看 `kline_*` 与 `fetch_market` 相关用例）
- [x] **Step 5: 提交** `fix(data): validate cached klines against the target day`

---

### Task 5: S8-2 P1-06 旧 Pack 已折叠国债冲突识别

**Files:**
- Modify: `src-tauri/src/core/pack.rs:73-90`（`PackFileMeta` 增加可选标记）
- Modify: `src-tauri/src/core/pack.rs`（`build_into` 写入标记；`verify_pack_dir` 容忍缺省）
- Modify: `src-tauri/src/core/pack_cmd.rs:259-299`（构建时记录「冲突检测已执行」）
- Modify: `src-tauri/src/core/data.rs:2100-2127`（`pack_bond` 按标记拒绝旧 Pack）
- Test: 对应模块 `#[cfg(test)]`

**Interfaces:**
- Produces: `PackFileMeta.conflict_checked: Option<bool>`（`#[serde(default)]`）。旧 Pack 缺省为 `None` → 视为「未执行冲突检测」。
- 语义：`pack_bond` 读取 `Bond10` 文件时，若 `conflict_checked != Some(true)`，不产出有效国债值，改写 gap（原因码 `PACK_BOND_CONFLICT_UNVERIFIED`），不静默当有效值。

- [x] **Step 1: 写失败测试**（旧 manifest（无标记）→ pack_bond 返回 None/gap；新 manifest（true）→ 正常返回；缺省不得被当作 true）
- [x] **Step 2: 运行确认失败**
- [x] **Step 3: 最小实现**
- [x] **Step 4: 运行确认通过**
- [x] **Step 5: 提交** `fix(pack): reject unverified bond rows from pre-conflict-check packs`

---

### Task 6: S9-1 P1-07 ERP 时效 + 数值域

**Files:**
- Modify: `src-tauri/src/core/compass/analysis/real_data.rs:565-605`（`erp_feature`）
- Modify: `src-tauri/src/core/compass/analysis/real_data.rs:318-345`（PE 最新值域）
- Modify: `src-tauri/src/core/compass/analysis/real_data.rs:238-243`（`latest_non_negative` 股息域）
- Modify: `src-tauri/src/core/compass/analysis/real_data.rs:918-935`（国债过滤）
- Test: 同文件 `#[cfg(test)]`

**Interfaces:**
- Produces: ERP 共同日与 `date` 相差 > `ERP_MAX_LAG_DAYS = 7` 时返回 `missing`（原因码 `R_ERP_STALE`）；PE/股息/国债统一使用 `valuation::PE_MAX` / `valuation::YIELD_MAX` 拒绝域外值。
- 语义：与既有 `snapshot_feature` 的 7 日对齐守卫保持一致口径。

- [x] **Step 1: 写失败测试**（ERP 共同日滞后 8 天 → missing；PE=20000 → R_PE_LATEST_INVALID；股息 60% → 拒绝；国债 60 → 拒绝）
- [x] **Step 2: 运行确认失败**
- [x] **Step 3: 最小实现**
- [x] **Step 4: 运行确认通过**
- [x] **Step 5: 提交** `fix(compass): bound ERP staleness and reject out-of-range inputs`

---

### Task 7: S9-2 P1-09 独立评估截止 + 历史完整性

**Files:**
- Modify: `src-tauri/src/core/compass/analysis/real_data.rs:1325-1360`（`assess_from_parts` / `latest_input`）
- Modify: `src-tauri/src/core/compass/analysis/real_data.rs:842-860`（`fetch_parts` 历史完整性）
- Test: 同文件 `#[cfg(test)]`

**Interfaces:**
- Produces: `eval_date` 为**独立评估截止**（当前交易日，非供应商末行）；`as_of` 仍为数据实际末行；两者不一致时写 gap 并加入 blocker `HISTORICAL_SERIES_INCOMPLETE`。
- 语义：不再用供应商末行冒充评估日；历史可得性仍保持 `unverified`（不做伪回放）。

- [x] **Step 1: 写失败测试**（末行早于评估日 → `eval_date` 仍为评估日 + blocker 含 `HISTORICAL_SERIES_INCOMPLETE`；序列完整 → 无该 blocker）
- [x] **Step 2: 运行确认失败**
- [x] **Step 3: 最小实现**
- [x] **Step 4: 运行确认通过**
- [x] **Step 5: 提交** `fix(compass): separate evaluation cutoff from vendor last row`

---

### Task 8: 复检 H1 — CI 自检脚本去机器绑定

**Files:**
- Modify: `installer/conflict_selftest.ps1:91,174,207`（1.2.16 载荷路径可覆盖 + 缺失时跳过）
- Test: 脚本自身输出 `C2_CONFLICT_1216_SKIP` / `C2_CONFLICT_SELFTEST_OK`

**Interfaces:**
- Produces: `-Payload1216 <path>` 参数或 `SHISUI_SELFTEST_1216_PAYLOAD` 环境变量；未提供且默认路径不存在时，用例 9/15/17 全部跳过并打印 SKIP（与用例 9 现状一致）。

- [x] **Step 1: 先复现**（把默认路径指向不存在位置跑脚本，确认当前会失败）
- [x] **Step 2: 最小实现**（统一守卫）
- [x] **Step 3: 验证**（脚本在缺载荷时 exit 0 且输出 SKIP；有载荷时全用例仍执行）
- [x] **Step 4: 提交** `fix(ci): skip legacy 1.2.16 cases when the payload fixture is absent`

---

### Task 9: 复检 H4 — serve 响应补 CSP 与 frame-ancestors

**Files:**
- Modify: `src-tauri/src/serve.rs:45-63,173-179`
- Test: `src-tauri/src/serve.rs` 内 `#[cfg(test)]`

**Interfaces:**
- Produces: 所有 serve 响应（含静态与 JSON）带 `Content-Security-Policy`（与 `tauri.conf.json` 同策略）与 `X-Frame-Options: DENY`。
- 注意：`index.html` 内联 `style=` 属性需要 `style-src 'unsafe-inline'`；不得放宽 `script-src`。

- [x] **Step 1: 写失败测试**（断言静态响应与 JSON 响应均含 CSP 头且含 `frame-ancestors 'none'`）
- [x] **Step 2: 运行确认失败**
- [x] **Step 3: 最小实现**
- [x] **Step 4: 运行确认通过**
- [x] **Step 5: 提交** `fix(serve): send CSP and frame-ancestors on every response`

---

### Task 10: 复检 M3 + M11 — 前端契约与转义

**Files:**
- Modify: `src/holdings-model.js:204`（`recompute` 契约）
- Modify: `src/app.js:1097-1105`（`commitHoldings` 传回调或去掉布尔）
- Modify: `src/app.js:1043-1052`（`normHolding` 不把 null 变 0）
- Modify: `src/app.js:2535`（OCR 预览 `dataUrl` 转义 + `data:image/` 前缀断言）
- Modify: `src/app.js:1839`（`javascript:` 协议白名单）
- Modify: `src/app.js:4610`（`status` 属性转义）
- Test: `tests/holdings-model.test.js` + 新增前端转义用例

**Interfaces:**
- 语义：`recompute` 统一为「保存成功后回调」，队列不再把布尔当函数调用；`normHolding` 保持 null（不伪造 0）。

- [x] **Step 1: 写失败测试**（队列在 `recompute` 为布尔时不得抛；`normHolding(null cost)` 不返回 0）
- [x] **Step 2: 运行确认失败**
- [x] **Step 3: 最小实现**
- [x] **Step 4: 运行确认通过**
- [x] **Step 5: 提交** `fix(web): align commit queue contract and escape injected attributes`

---

### Task 11: 复检 H5 / M4 / M10 — 口径标注、注册表版本、README

**Files:**
- Modify: `src-tauri/src/core/signals.rs`（`TechObs` 增加价格口径字段）
- Modify: `src/app.js`（技术观察处展示口径）
- Modify: `installer/setup.nsi:503`（`DisplayVersion` 写四段）
- Modify: `README.md`（补 `--serve`/功能边界、修快捷键为 F11、补罗盘与近期版本）

**Interfaces:**
- 语义：技术观察显式标注「未复权、不含分红」；注册表 `DisplayVersion` 使用 `PRODUCT_VERSION4`。

- [x] **Step 1: 写失败测试**（Rust：TechObs 序列化含口径字段；installer 自检断言 DisplayVersion 用四段）
- [x] **Step 2: 运行确认失败**
- [x] **Step 3: 最小实现**
- [x] **Step 4: 运行确认通过**
- [x] **Step 5: 提交** `docs(release): label price basis and write four-part DisplayVersion`

---

## 验收与回报

每批回报模板：

```text
提交：<sha> <subject>
改动文件：<list>
测试：scripts/test.ps1 → <result>（Rust N passed/1 ignored、node M）
真实入口验证：<命令/结果>
NOT_RUN：<list>
```

## 明确不做（本轮）

- 不 push、不升版本、不发布、不建 tag。
- 不改 evidence-ledger Batch 1–3 的 UI 语义。
- 不做 Authenticode 签名、不做跨平台、不做 `app.js`/`data.rs` 大拆分。
- 不重写「未复权」口径本身（只做标注；换复权源需另立数据契约）。

---

## 完成状态（2026-12-11 回填）

本计划 11 个 Task 的「写失败测试 → 确认失败 → 最小实现 → 确认通过 → 提交」全部执行完毕；
提交见 `docs/acceptance/shisui/s7-s9-remediation/report.md` 第 1 节。

**与计划的两处偏离：**

- Task 4（S8-1）新增了一条计划外的测试 `rejected_cache_within_retry_window_is_served_stale_without_refetch`：
  缓存命中被拒后每次读取都会重抓，对长期不完整的标的是网络风暴，因此加了 5 分钟重试窗口。
- Task 8（H1）需要先加 `-Payload1216` 覆盖参数才能复现失败（该参数本身是测试脚手架），
  复现确认失败后才加守卫。

**未完成的门禁：** `docs/PLAN.md` §11.3 要求每批做真实入口验证，这部分**全部 NOT_RUN**；
逐项清单见验收报告第 3、5 节。因此 P1-01/02/05/06/07/09 只能声明「代码与反例测试完成」，
不能声明缺口已关闭。
