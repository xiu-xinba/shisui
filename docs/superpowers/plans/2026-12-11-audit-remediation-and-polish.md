# 拾穗（Shisui）全面审查修复与前端深度美化实施计划

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 按 [设计规范](../specs/2026-12-11-audit-remediation-and-polish-design.md) 逐项修复 2026-12-11 全面审查的全部安全、数学/时区、并发竞态、安装器与测试问题，并完成「宋刻书卷 × 朱砂账簿」体系的前端深度视觉精修与契约对齐。

**Architecture:** 保持 Tauri 2 + Rust 2021 + 原生 HTML/CSS/JS + ECharts 5.5.1 既有架构与三运行时（`tauri` / `--serve` / `demo`）边界不变；按「后端安全与计算 → 前端安全、并发与可测性 → CSS/ECharts 深度精修 → 安装器/CI/文档收尾」四批共 12 个独立可验证 Task 推进。

**Tech Stack:** Rust 2021 (`tauri 2`, `hyper 1.12`, `ureq 2.10`, `ring 0.17`, `chrono`, `calamine`, `windows 0.62`), Vanilla JS (UMD + `node:test`), CSS3 tokens, ECharts 5.5.1, NSIS + PowerShell 5.1.

**Spec:** [2026-12-11-audit-remediation-and-polish-design.md](../specs/2026-12-11-audit-remediation-and-polish-design.md)

## Global Constraints

- 保持版本不变：`src-tauri/Cargo.toml` 与 `src-tauri/tauri.conf.json` 保持 `1.4.0`，`installer/version.4th` 保持 `10`。
- 不 push、不发布、不建 tag，不读写真实 `%APPDATA%\ashare-quant` 或 `E:\Shisui`。
- 不删除工作区 `.mimosa/`、`.worktrees/`、根目录 `原型/` 与 `research/`。
- 严格保留 `PRODUCT.md` 边界：只陈述事实与缺口，不生成买卖指令、目标价或收益预测；不向前端或日志外发 AI Key。
- 保持 `UX-CONTRACT.md` 布局预算（`980×640` / `1280×820` 首屏目标）、红涨绿跌（`--up` / `--down`）、`aria-disabled="true"` + `aria-busy="true"` 忙碌态焦点保持。
- 沙箱中若 `node.cmd` 或 `win_peer` 受限，需明确区分本地沙箱执行结果与完整宿主机/CI 验证状态。

## Review Focus

1. **非期望输入绕过文件/路径约束**：导入畸形文件名（含 `<img onerror=...>` / 引号）、`save_financial_report` 传 `../` 或盘符路径、`run_ocr`/`parse_holdings_file` 传未授权路径或 UNC 路径、`base_url` 含 `userinfo@` / `?` / `#`。
2. **异步与取消竞态导致状态撕裂**：更新校验途中点击取消再立即点击安装、快速切换页面时延迟 `requestAnimationFrame` 图表回调触发、并发 `loadHoldings` 与 `refreshMarket` 早启刷新按钮。
3. **金融边界与跨时区输入**：摊薄负成本（`cost < 0`）在后端研报与前端账簿/明细中的成本合计、浮盈金额与 `—` 收益率；空切片/`NaN`/`<=0` 收盘价；非东八区机器跨日时段的交易日历门禁。
4. **窄窗/高 DPI/深色模式可访问性与裁剪**：`1279.2px`（125%/150% 缩放）下罗盘断点、展开 `#ai-model-pop` 是否越出卡片、`sheet` 滚动时底部 22px 是否透字、全屏按 `Escape` 关闭下拉框是否误退全屏、深色 `--accent-ink` 对比度。
5. **安装器跨目录与尾斜杠边缘场景**：同 3 段版本不同第 4 段的跨目录升级、`setup.nsi` 传入带尾随 `\` 的 `/D=` 路径。

---

### Task 1: Rust 后端路径穿越与本地文件访问收口

**Files:**
- Modify: `src-tauri/src/core/research_cmd.rs:205-212, 316-325`
- Modify: `src-tauri/src/main.rs:169-212, 760-846`
- Modify: `src-tauri/src/core/holdings_import.rs:55-96`
- Modify: `src-tauri/tauri.conf.json:26-36`
- Test: `src-tauri/src/core/research_cmd.rs`、`src-tauri/src/core/holdings_import.rs`、`src-tauri/src/main.rs` 内 `#[cfg(test)]`

**Interfaces:**
- Produces: `register_picked_path(path: &Path)` 与 `require_picked_path(raw: &str) -> Result<PathBuf, String>`（`main.rs` 内部白名单）；`save_financial_report` 复用 `R::normalize_financial` 与 `validate_path_id` + `assert_candidate_path_inside` / `assert_written_path_inside`。

- [ ] **Step 1: Write failing tests**
  - 在 `research_cmd.rs` 增加 `save_financial_report_in_rejects_traversal_and_rooted_code`（测试 `code = "../ai_config"`、`period = "..\\evil"`、`code = "C:\\evil"` 均返回 `Err` 且不写入目标目录外）。
  - 在 `main.rs` 增加 `picked_path_whitelist_rejects_unpicked_and_unc_paths`（未通过 picker 登记的路径与 `\\server\share\a.csv` 必须被拒绝）。
  - 在 `holdings_import.rs` 增加 `decode_text_rejects_invalid_utf8_with_bom` 与有界读取超限测试。
- [ ] **Step 2: Run tests to verify failure**
  - Run: `cargo test --manifest-path src-tauri/Cargo.toml --offline save_financial_report_in_rejects`
  - Expected: FAIL（函数/校验尚未存在）。
- [ ] **Step 3: Implement path & file reading hardening**
  - 抽取 `save_financial_report_in(dir: &Path, report: &mut R::FinancialReport)`：先调用 `R::normalize_financial(report)?`、校验 `validate_path_id(&format!("{}-{}", report.code, report.period))?`，在 `write_atomic` 前后调用 `assert_candidate_path_inside` / `assert_written_path_inside`；`save_research_bundle_in` 第 209 行将 `let _ =` 改为 `.map_err(...)`。
  - 在 `main.rs` 新增 `AUTHORIZED_PICKED_PATHS: OnceLock<Mutex<HashSet<PathBuf>>>`；`pick_image` / `pick_holdings_file` 选中后登记（同时校验非 UNC）；`run_ocr` 与 `parse_holdings_file` 先经 `require_picked_path` 校验（并保留 `OCR_TEST_IMAGE` 显式环境变量路径登记如适用）。
  - `holdings_import::parse_holdings_file` 与 `main.rs::read_ocr_preview` 改用 `File::open` + `.take(MAX + 1)` 流式有界读取，拒绝 `len > MAX`；`decode_text` UTF-8 BOM 分支改用严格 `std::str::from_utf8`。
  - 确认前端 `src/` 无 `asset:`/`convertFileSrc` 引用后，关闭 `src-tauri/tauri.conf.json` 中 `assetProtocol.enable`（置 `false` 或移除多余 scope 与 CSP `asset:`）。
- [ ] **Step 4: Run tests to verify pass**
  - Run: `cargo test --manifest-path src-tauri/Cargo.toml --offline`
  - Expected: 新增单测全部 PASS。

---

### Task 2: AI 端点校验、Response 限流与 `--serve` 隔离收口

**Files:**
- Modify: `src-tauri/src/core/ai_endpoint.rs:63-102, 260-280`
- Modify: `src-tauri/src/main.rs:971-1005`
- Modify: `src-tauri/src/serve.rs:365-376`
- Modify: `src-tauri/src/core/quota.rs:36-52, 455-475`
- Test: `src-tauri/src/core/ai_endpoint.rs`、`src-tauri/src/serve.rs`、`src-tauri/src/core/quota.rs` 内 `#[cfg(test)]`

**Interfaces:**
- Produces: `validate_base_url` 拒绝 `@` / `?` / `#` / `\` / 控制字符；`quota::fetch_quotas_with_override(overridden: bool)` 或内部检查 `store::data_dir_overridden()` 隔离宿主机 3 家 CLI 凭据。

- [ ] **Step 1: Write failing tests**
  - 在 `ai_endpoint.rs` 增加 `rejects_userinfo_query_fragment_and_control_chars`（并更新原第 266 行接受 `user:pass@` 的断言）。
  - 在 `quota.rs` 增加 `overridden_data_dir_skips_host_home_cli_cards` 与 `mask_github_login_hides_middle_chars`。
- [ ] **Step 2: Run tests to verify failure**
  - Run: `cargo test --manifest-path src-tauri/Cargo.toml --offline rejects_userinfo_query`
  - Expected: FAIL。
- [ ] **Step 3: Implement endpoint, serve, and quota hardening**
  - `validate_base_url` 拒绝 `raw`/`base` 中控制字符、`authority.contains('@')`、`rest.contains('?')`、`rest.contains('#')`、`rest.contains('\\')`。
  - `main.rs::ai_request` 改用 `core::data::read_body_limited_str(resp, 20 * 1024 * 1024)` 读取响应体。
  - `serve.rs::peer_is_current_user` 在 `#[cfg(not(windows))]` 默认返回 `false`，仅 `std::env::var("SHISUI_SERVE_ALLOW_UNVERIFIED_PEER").as_deref() == Ok("1")` 时放行。
  - `quota.rs` 当 `crate::core::store::data_dir_overridden()` 为 `true` 时，`codex_card`、`copilot_card`、`claude_card` 短路返回 `status: "empty"`, `status_text: "隔离模式已跳过"`, `note: Some("使用 --data-dir 隔离运行时不读取宿主机本机凭据目录")`；`copilot_card` 对 `login` 调用掩码辅助函数脱敏；`fetch_quotas` 将 4 个 `.join().unwrap()` 改为安全兜底错误卡。
- [ ] **Step 4: Run tests to verify pass**
  - Run: `cargo test --manifest-path src-tauri/Cargo.toml --offline ai_endpoint quota`
  - Expected: PASS。

---

### Task 3: 更新阶段锁、版本号边界与交易日历 UTC+8 统一

**Files:**
- Modify: `src-tauri/src/core/update.rs:90-103, 149-160, 470-492`
- Modify: `src-tauri/src/core/trading_calendar.rs:610-616`
- Modify: `src-tauri/src/core/raw_archive.rs:148-158`
- Modify: `src-tauri/src/core/pack.rs:600-645`
- Modify: `src-tauri/src/main.rs:70-85`
- Test: `src-tauri/src/core/update.rs`、`src-tauri/src/core/trading_calendar.rs` 内 `#[cfg(test)]`

**Interfaces:**
- Consumes: `crate::core::data::now_cst()`（东八区当前 `NaiveDate`）
- Produces: `update::valid_version` 严格 `u32` 段解析；`helper_script` 传 `/D=<exe_dir>` 且锁定脚本移除 `FileShare::Delete`；日历与日期键统一走 `now_cst()`。

- [ ] **Step 1: Write failing tests**
  - 在 `update.rs` 增加 `valid_version_rejects_u32_overflow` 与 `helper_script_uses_read_only_share_and_passes_install_dir` 断言。
  - 在 `trading_calendar.rs` 验证 `today_report_decision_uses_cst_date`（确保不依赖 `Local::now()` 偏移）。
- [ ] **Step 2: Run tests to verify failure**
  - Run: `cargo test --manifest-path src-tauri/Cargo.toml --offline valid_version_rejects_u32_overflow`
  - Expected: FAIL。
- [ ] **Step 3: Implement update & UTC+8 fixes**
  - `update.rs::valid_version` 校验每段长度与 `seg.parse::<u32>().is_ok()`；`version_parts` 改用 `u32`；`$guard` 改用 `[IO.FileShare]::Read`；`Start-Process` 尾参数安全传入无尾斜杠无额外引号的 `/D=$installDir`（仅当 `current_exe().parent()` 可确定时）。
  - `trading_calendar.rs`、`raw_archive.rs`、`pack.rs`、`main.rs` 涉及交易日日期键之处统一使用 `crate::core::data::now_cst()`。
- [ ] **Step 4: Run tests to verify pass**
  - Run: `cargo test --manifest-path src-tauri/Cargo.toml --offline update trading_calendar`
  - Expected: PASS。

---

### Task 4: 金融计算边界、线程健壮性、负成本与分位数统一（后端）

**Files:**
- Modify: `src-tauri/src/core/store.rs:95-115`
- Modify: `src-tauri/src/core/portfolio.rs:150-176`
- Modify: `src-tauri/src/core/report.rs:200-230, 565-605`
- Modify: `src-tauri/src/core/signals.rs:69-145`
- Modify: `src-tauri/src/core/data.rs:1620-1640, 1756-1775, 2405-2470`
- Modify: `src-tauri/src/core/etf_metrics.rs:155-215`
- Modify: `src-tauri/src/core/compass/analysis/real_data.rs:425-485, 680-705`
- Test: 各对应文件内 `#[cfg(test)]`

**Interfaces:**
- Produces: `store::validate_holdings` 拒绝 `NaN`/`Inf`/负 `shares`；`signals::rsi_last` / `drawdown_depth` / `technical_observations` 全边界安全；`report` 支持 `cost < 0`（绝对浮盈计入，收益率 `<= 0` 标 `—`）；`data::percentile_last` 统一为 `(below + 0.5 * equal) / n`；`real_data::build_inputs` $O(N \log N)$ 预排序。

- [ ] **Step 1: Write failing tests**
  - `store.rs`: `save_holdings_rejects_non_finite_and_negative_shares`
  - `portfolio.rs`: `by_index_ignores_negative_and_nan_shares`
  - `report.rs`: `report_includes_negative_diluted_cost_in_pnl_without_inverting_pct`
  - `signals.rs`: `rsi_last_and_drawdown_handle_empty_and_non_positive_inputs`
  - `data.rs`: `percentile_last_matches_midpoint_tie_rank`
  - `real_data.rs`: `price_and_volume_percentiles_dedup_unsorted_points`
- [ ] **Step 2: Run tests to verify failure**
  - Run: `cargo test --manifest-path src-tauri/Cargo.toml --offline negative_diluted_cost rsi_last_and_drawdown`
  - Expected: FAIL / panic。
- [ ] **Step 3: Implement math, thread, and performance fixes**
  - `store.rs`: 在 `save_holdings_to` / `save_holdings_checked_to` 开头校验每项 `shares.is_finite() && shares >= 0.0` 及 `cost.is_finite()`。
  - `portfolio.rs`: `by_index` 条件加入 `p.holding.shares > 0.0 && p.holding.shares.is_finite()`。
  - `report.rs`: 改 `let has_cost = r.holding.cost.is_finite() && r.holding.cost != 0.0;`；当组合/单标的累计成本 `<= 0.0` 时保留 `pnl` 金额并将 `pnl_pct` 显式置 `None`（渲染为 `—`）。
  - `signals.rs`: `rsi_last_impl` 防空切片下溢、`drawdown_depth` 防 `hi <= 0.0`、`technical_observations` 拒绝含非有限或 `<= 0.0` 元素的收盘序列。
  - `data.rs`: 替换 `fetch_online_market` 中 12 处 `.join().unwrap()` 为错误捕获；`csindex_indicator_uncached` 过滤 `f.is_finite()`；`percentile_last` 对齐 `(below + 0.5 * equal) / n`（如原有单测断言 `1.0` 则同步核查并修正）。
  - `etf_metrics.rs`: 改用 `1e-9` 容差及括号深度匹配提取 JS 数组。
  - `real_data.rs`: `price_percentile` 与 `volume_percentile` 按日期去重排序；`build_inputs` 先预排序去重一次后用 `partition_point` 切片。
  - 收敛可迁入 `#[cfg(test)]` 的 `#[allow(dead_code)]` 项并确认 `cargo clippy --locked --all-targets -- -D warnings` 零告警。
- [ ] **Step 4: Run Rust full check**
  - Run: `cargo clippy --manifest-path src-tauri/Cargo.toml --offline --all-targets -- -D warnings` && `cargo test --manifest-path src-tauri/Cargo.toml --offline`
  - Expected: clippy 退出 0；Rust 全部非沙箱限制测试通过。

---

### Task 5: 前端安全加固（全量 XSS 转义、`bridge.js`、`web-adapter.js` 与 `update-ui.js`）

**Files:**
- Modify: `src/bridge.js:6-94`
- Modify: `src/web-adapter.js:170-200, 331-360, 470-610`
- Modify: `src/web-fixtures.js:350-355`
- Modify: `src/update-ui.js:1-110`
- Modify: `src/app.js:235-237, 885-995, 1295-1310, 1995-2010, 2569-2615, 2965-2975, 3310-3520`
- Test: `tests/bridge.test.js`（新建）、`tests/web-adapter-sandbox.js`、`tests/view-guard.test.js`

**Interfaces:**
- Produces: `esc()` 转义 `'` -> `&#39;`；`update-ui.js` 独立 `escText` HTML 转义回退与 `clampPercent`；`bridge.js` 读取后移除 `<meta name="shisui-serve-token">`；`web-adapter.js` 解码 `[::ffff:7f00:1]`。

- [ ] **Step 1: Write failing tests**
  - 创建 `tests/bridge.test.js`：测试读取 `<meta name="shisui-serve-token">` 后立即从 DOM 移除、HTTP `401/403/413/415` 错误映射、`serveLocalOnly` 拒绝非本地命令。
  - 在 `tests/web-adapter-sandbox.js` 增加模块缓存重置并测试 `isPrivateHost` 拒绝 `http://[::ffff:7f00:1]/v1` 及 `"1.4.0-web"` 版本号与 camelCase/snake_case 参数兼容。
- [ ] **Step 2: Run tests to verify failure**
  - Run: `node --test tests/bridge.test.js`（在常规/可访问 Node 环境）
  - Expected: FAIL。
- [ ] **Step 3: Implement frontend security & adapter parity**
  - `src/app.js`: 增强 `esc()` 转义单引号；补齐 `renderImportResult`（第 2600 行 `metaText`）及 `renderOverview`、`peEvidenceRow`、`peEvidenceRowRs`、`rsSentiment`、`rsValuation`、`rsChecklist`、`researchWorkbenchHtml`、`renderPortfolioReview`、`loadEtfVerify`、`reportStatusHtml` 全部缺失转义的插值。
  - `src/update-ui.js`: 为 `escText` 实现真实字符替换转义；`progressHtml` 对 `percent` 用 `Number.isFinite` 钳位到 `0..100`。
  - `src/bridge.js`: 读取 token 后调用 `meta.remove()`。
  - `src/web-adapter.js` & `src/web-fixtures.js`: 修复 `isPrivateHost` 解析 `[::ffff:xxxx:yyyy]` 为 IPv4 校验；同步版本号 `"1.4.0-web"`；`get_etf_metrics` / `save_holdings_checked` 双兼容 camelCase/snake_case；清理 `fileTokens` 过期条目。
- [ ] **Step 4: Run tests to verify pass**
  - Run: `node --test tests/bridge.test.js tests/view-guard.test.js tests/ai-providers-model.test.js`
  - Expected: PASS。

---

### Task 6: 前端并发竞态、负成本一致、ECharts 健壮性与无障碍契约补全

**Files:**
- Modify: `src/research-model.js:245-280`
- Modify: `src/update-ui.js:150-295`
- Modify: `src/app.js`（`loadHoldings`、`refreshMarket`、`navigate`、`initHoldingChart`、`renderIndexChart`、`bindModelPicker`、`renderCompass`、`syncCompassSecondarySummary`、忙碌按钮与 `aria-live`、`confirm` 文案、捕获阶段 `Escape`、死代码清理）
- Modify: `src/index.html`（如涉及容器微调）
- Test: `tests/research-model.test.js`、`tests/update-ui.test.js`（新建）

**Interfaces:**
- Produces: `RM.portfolioStats` 负成本计入成本基数与绝对浮盈（成本 `<= 0` 时 `pnlPct = null`）；`update-ui.js` 导出 `createUpdateController` / 状态机供测试并防取消竞态；`renderCompass` 含 3 个 `.cp-secondary`（含「技术指令说明」）与 `"读取失败"` 状态。

- [ ] **Step 1: Write failing tests**
  - 创建 `tests/update-ui.test.js`：测试 `verifying` 取消后立即重点安装不触发旧流程、`A/B` 变更触发 `reconfirm`、`done` 后解除关闭拦截。
  - 更新/扩充 `tests/research-model.test.js`：验证负摊薄成本计入 `pnlCount`/`cost`/`pnl` 且 `pnlPct === null`。
- [ ] **Step 2: Run tests to verify failure**
  - Run: `node --test tests/update-ui.test.js tests/research-model.test.js`
  - Expected: FAIL。
- [ ] **Step 3: Implement state, chart, a11y & contract fixes**
  - `src/research-model.js` + `src/app.js` 持仓计算：统一支持有效负成本（`cost != 0 && Number.isFinite(cost)`），收益率仅在 `cost > 0` 时计算，否则显示 `—`。
  - `src/update-ui.js`：增加 `updateInstallSeq` 守卫全部异步分支与 15 秒定时器；`"done"` 时更新 `state.updateInstalling = false`。
  - `src/app.js`：
    - 修复 `loadHoldings()` 在途合并与状态置 `"ready"` 时序；`refreshMarket()` 增加 `state.marketRefreshing` 守卫直到全量结束。
    - 抽取共享安全图表数据规范化与构建辅助函数，在 `requestAnimationFrame` 内二次校验当前页与激活标签，防止切页泄漏；`resize` 经 `requestAnimationFrame` 节流。
    - `#rw-import-file` `change` 后清空 `value = ""`；非按钮 `[data-nav]` 键盘激活补传 `researchMode`。
    - 忙碌态按钮（`wireResearchWorkbench`、`[data-retry-market]`、`bindAiEditor`、`renderDataPanel`、`wireHoldingsConflictReload`）改用 `aria-disabled="true"` + `aria-busy="true"` + 事件守卫；移除大型多卡容器的 `aria-live="polite"`。
    - 按规格修复 `#ai-model` / `#ai-model-search`（唯一 `role="combobox"` + `aria-activedescendant` + `focusout` 关闭）与 `#ai-model-caret`（初始 `aria-expanded="false"` + `aria-controls="ai-model-pop"`）；全局捕获阶段 `Escape` 优先关闭 `#ai-model-pop`。
    - `renderCompass` 补第 3 个折叠区「技术指令说明」，`syncCompassSecondarySummary` 检查 `walkforwardError` 显示 `"读取失败"`；删除持仓 `confirm` 写清名称/代码与影响范围；清理死函数及被 `update-ui.js` 覆盖的重复函数。
- [ ] **Step 4: Run tests to verify pass**
  - Run: `node --check src/*.js` && `node --test tests/*.test.js`
  - Expected: PASS。

---

### Task 7: CSS 缺陷修复（裁剪、漏底、对比度、冲突、断点与 Reduced Motion）

**Files:**
- Modify: `src/styles.css`
- Modify: `src/layout.css`
- Modify: `src/research.css`
- Modify: `src/quota.css`
- Modify: `src/update-ui.js`（同步 `ol.update-steps-bar` 类名）

**Interfaces:**
- Produces: 修复 `.settings-card-ai` 裁剪、`.sheet` 22px 漏底、暗色 `--accent-ink` 对比度、`ol.update-steps-bar`、`.quota-not-queried` / `.ai-review-model`、`1279.98px` / `≤680px` 响应式与 `prefers-reduced-motion` 精确降噪。

- [ ] **Step 1: Verify selector & layout rules**
  - 对照 `UX-CONTRACT.md` 第 1 节样式归属表检查 4 个 CSS 文件无错位规则。
- [ ] **Step 2: Apply all structural & a11y CSS fixes**
  - 移除 `.settings-card-ai { overflow: hidden }`，保持内部侧栏与主区边框完整。
  - 修复 `.sheet > .sheet-actions, .sheet .sheet-actions` 与 `.import-confirm` 底部 `22px` 漏底（`padding-bottom: 22px; margin-bottom: -22px;` 或等价贴底处理）。
  - 暗色主题下 `.settings-panel [data-close-pref].active`、`.theme-option-state`、`.update-version-row .to`、`.action-card li::marker` 改用 `var(--accent-ink)`。
  - `ol.update-flow` 重命名为 `ol.update-steps-bar`（同步 `update-ui.js`）；新增 `.quota-not-queried`（`grid-column: 1 / -1`）与 `.ai-review-model`；`.btn:hover:not(:disabled):not([aria-disabled="true"])`。
  - `research.css:302` 改为 `@media (max-width: 1279.98px)`；`≤680px` 修复 `.import-sheet .row-grid` 横向滚动与 `.ov-pe-row`/`.rs-pe-row` 列宽，3 格 `.overview-ledger .ledger-metric:last-child` 在 2 列时通栏；`quota.css:89` 统一 `980px`；`.sheet` 用 `100dvh`；修复 `prefers-reduced-motion` 不扼杀 `.spinner` 并尊重 `[data-motion="full"]`。
  - 清理死选择器（`.date-chip`、`.cp-grid`/`.cp-card`）与被覆盖重复块，迁回 `#tab-research` 规则至 `research.css`，字面颜色替换为语义令牌。
- [ ] **Step 3: Check CSS syntax & zero regressions**
  - 检查无重复冲突声明并对照 `980×640` / `1280×820` 垂直高度影响。

---

### Task 8: 前端「宋刻书卷 × 朱砂账簿」深度视觉精修与 ECharts 纸面化升级

**Files:**
- Modify: `src/styles.css`
- Modify: `src/layout.css`
- Modify: `src/research.css`
- Modify: `src/quota.css`
- Modify: `src/app.js`（ECharts `option` 与空态/细节微标记，保持既有测试/DOM ID 不破坏）

**Interfaces:**
- Consumes: Task 7 修复后的四层语义令牌体系
- Produces: 统一 2px 圆角秩序、纸墨层次阶梯、表格与账簿数字排版精雕、微交互与空态引导统一、ECharts 宋刻纸面化图表主题。

- [ ] **Step 1: Refine token layering, radii & surface rhythm**
  - 将 `.cell`（10px）、`.mini-seg`（8px/6px）、`.apc-badge`（999px）等局部偏离圆角收拢进 `2px` / `4px` 账簿体系；微调深浅两套主题的表面明度与 hairline 层次（如顶部微细内线、设置分组卡呼吸留白、左轨日期标牌排版精致化）。
- [ ] **Step 2: Refine typography, ledgers, tables & empty/interactive states**
  - 打磨 `.ledger-value` / `.unit` / `.hold-num` / `.ov-kv` 对齐与字体权重；统一 `.ov-focus` / `.hold-row` / `.cp-row` / `.ai-provider-card` / `.ai-preset-card` 的朱砂左标线、选中高亮与键盘焦点反馈；美化原生 `<details>` 折叠面板与空态引导块（空持仓、无搜索结果、待导入、未生成研报）。
- [ ] **Step 3: Upgrade ECharts visual integration**
  - 在 `app.js` 抽取统一 ECharts 主题辅助函数：用主题 CSS 变量构建坐标轴细线、虚线网格、十字准星、区域微渐变与账簿风格 Tooltip（`--surface` 背景、`--hairline` 边框、宋体标题、`tabular-nums` 对齐数字）。
- [ ] **Step 4: Syntax & contract check**
  - Run: `node --check src/app.js` && `node --test tests/*.test.js`
  - 核查所有 DOM ID、`aria-*` 与 `UX-CONTRACT.md` 预算指标仍成立。

---

### Task 9: 安装器与发布脚本加固（4 段版本、尾斜杠与自检净化）

**Files:**
- Modify: `installer/setup.nsi:9-72, 150-175, 350-525, 670-750`
- Modify: `installer/build_release.ps1:150-165, 305-365`
- Modify: `installer/check_versions.ps1:65-90`
- Modify: `installer/retire_old_uninstaller.ps1:1-50`
- Modify: `installer/conflict_selftest.ps1:90-220`
- Modify: `installer/retire_old_selftest.ps1:15-40`

- [ ] **Step 1: Inspect & add self-test assertions**
  - 在 `check_versions.ps1` 增加 4 段版本一致性检查；在 `conflict_selftest.ps1` / `retire_old_selftest.ps1` 用仓库内合成夹具替换 `C:\Users\31948\...` 与 `E:\Shisui...` 硬编码路径，确保无本地残留路径也能跑通全部用例。
- [ ] **Step 2: Fix `setup.nsi` & PowerShell installer scripts**
  - `build_release.ps1` 向 `makensis` 额外传入 `/DPRODUCT_VERSION_FULL=$versionFull`，`setup.nsi` 的 `BrandingText`、欢迎页、`.shisui-owned`、`check_install_conflict.ps1`、`write_pending.ps1`、`retire_old_uninstaller.ps1` 均使用 `${PRODUCT_VERSION_FULL}`（默认回退与 `PRODUCT_VERSION4` 一致）。
  - 在 `setup.nsi` `.onInit` 与调用 PowerShell 前剥离目录尾随 `\`，防止 `\"` 引号转义。
  - 删除 `retire_old_uninstaller.ps1` 第 31–45 行重复 `if ($Undo)` 死代码块，移除 stale 默认版本 `"1.2.23"`。
  - `build_release.ps1` 修复 `.shisui-files`/`.shisui-dirs` 硬编码末行检查为集合校验；`$requiredLicenses` 补齐 `ONNX-Runtime-ThirdPartyNotices.txt`、`MPL-2.0.txt`、`Zlib.txt`；`icacls.exe` 补充 `$LASTEXITCODE` 检查。
- [ ] **Step 3: Run all installer self-tests**
  - Run: `powershell -NoProfile -ExecutionPolicy Bypass -File installer/check_versions.ps1` 及全套 7 个 `installer/*_selftest.ps1` + `Test-ReleasePathGuard`
  - Expected: 全部输出 `*_OK` 且退出码 0。

---

### Task 10: 测试脚本、CI 与烟测完善

**Files:**
- Modify: `scripts/test.ps1`
- Modify: `scripts/smoke_release.ps1`
- Modify: `.github/workflows/ci.yml`
- Modify: `tests/layout-model.test.js`（如有需要补充覆盖）

- [ ] **Step 1: Expand `scripts/smoke_release.ps1`**
  - 增加 `--serve` 负向测试：无 token 返回 `401`、错误 `Origin` 返回 `403`、响应含 `Content-Security-Policy` 与 `X-Frame-Options`、同 `--data-dir` 二次启动触发 `SERVE_DATA_DIR_IN_USE`、拒绝未受检 `save_holdings`、允许 `load_holdings_state` + `save_holdings_checked` CAS 往返与冲突返回。
- [ ] **Step 2: Align `scripts/test.ps1` & `.github/workflows/ci.yml`**
  - `scripts/test.ps1` 为 `cargo clippy`/`cargo test` 增加 `--locked`，将新建 `tests/bridge.test.js` 与 `tests/update-ui.test.js` 加入 `$nodeTestFiles` 与语法检查，并增加 `-Smoke` 开关调用 `smoke_release.ps1`。
  - `.github/workflows/ci.yml` 增加新测试文件运行以及许可证完整度静态验证步骤。
- [ ] **Step 3: Verify smoke & test scripts**
  - Run: 对应检查命令验证无语法与逻辑错误。

---

### Task 11: 文档与验收口径同步

**Files:**
- Modify: `installer/payload/README.txt`
- Modify: `README.md`
- Modify: `DESIGN.md`
- Modify: `UX-CONTRACT.md`
- Modify: `.impeccable/design-full.md`
- Modify: `.impeccable/surfaces/overview.md`
- Modify: `docs/PLAN.md`
- Modify: `THIRD_PARTY_NOTICES.md`

- [ ] **Step 1: Fix user-facing & engineering docs**
  - `installer/payload/README.txt`: 将 `Enter 进入全屏` 改为 `F11 切换全屏 / Esc 退出`，补齐 5 个主导航项（`总览 / 持仓 / 研判 / 罗盘 / 每日研判`），删除重复段落。
  - `README.md`: 同步 `scripts/test.ps1` 完整检查列表。
  - `DESIGN.md` & `.impeccable/*`: 将精确深浅色 hex、`--font-body: 14px`、圆角语义、总览左右列顺序与 216px/56px 侧栏断点与实际 CSS 对齐。
  - `UX-CONTRACT.md`: 确认第 3 折叠区「技术指令说明」及最新视觉精修状态与代码一致。
  - `docs/PLAN.md`: 消除第 376–380 行与第 421 行对 `1.4.0.8` 状态的矛盾。
  - `THIRD_PARTY_NOTICES.md`: 补充对 `Unicode-3.0`、`BSD-2-Clause`、`ISC`、`CDLA-Permissive-2.0` 的说明。

---

### Task 12: 全量回归验证与可视化审查收尾

**Files:**
- Create/Update: `docs/acceptance/shisui/audit-remediation-2026-12-11/report.md`（如实记录本次全部实测命令、结果与任何环境受限项）

- [ ] **Step 1: Run Rust & JS & Installer full verification**
  - Run: `cargo clippy --manifest-path src-tauri/Cargo.toml --locked --all-targets -- -D warnings`
  - Run: `cargo test --manifest-path src-tauri/Cargo.toml --locked`
  - Run: `scripts/test.ps1`（及 `smoke_release.ps1`）
- [ ] **Step 2: Visual & browser inspection**
  - 启动本地静态预览或 `--serve` 验收前端 6 页、弹层、模型下拉、深/浅主题、宽窄断点（`980×640`、`1280×820`、`1440×900`、`≤680px`）。
- [ ] **Step 3: Freshness check & final review**
  - 使用 `superpowers:verification-before-completion` 与 `superpowers:requesting-code-review` 核对最终 diff，确认无遗漏问题、无临时文件污染、版本号保持 `1.4.0.10`。

---

## Self-Review

- **Spec 覆盖度**：已 100% 映射规范 §3（Task 1–4）、§4（Task 5–6）、§5（Task 7–8）、§6（Task 9–11）、§7（Task 12）。
- **一致性检查**：负摊薄成本（`report.rs` + `research-model.js` + `app.js`）、`--serve` 4 卡隔离（`quota.rs`）、唯一 `role="combobox"`（`#ai-model-search`）均按已批准规范统一签名与行为。
- **沙箱边界说明**：若沙箱对 `node.cmd` 与 `win_peer` 继续受限，将在执行阶段如实报告并向用户请求必要权限（`BypassSandbox`）或给出精确验证状态，不隐瞒任何未实测项。
