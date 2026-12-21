# 批次 2 欠账收口与隔离补测验收报告（2026-12-21）

- **日期**：2026-12-21
- **版本**：保持 `1.5.3`（未修改 `Cargo.toml`/`Cargo.lock`，未发布新 Release）
- **基线**：`310333a`（已推 `origin/main`）

## 1. 交付项与提交

1. **`A-16` 报告与证据快照引用 `pack_id` / `pack_hash`（`8f2ec40`）**
   - `MarketSnapshot` 与 `research::EvidenceSnapshot` 新增可选 `pack_hash`（来自 `LoadedPack.current.manifest_sha256`）及 `pack_id` 透传；每日研判 `report::render` 与研报 `research::report_markdown` 仅在真实使用 Pack 时输出 `pack_id` + `manifest sha256`，纯在线模式不伪造；`validate_report` 同步扫描新字段。
   - 新增单测：`core::research::tests::snapshot_and_markdown_propagate_pack_id_and_hash`、`core::report::hs300_report_tests::report_render_includes_pack_id_and_hash_only_when_present`。
2. **`A-06` 罗盘决策日志复盘提醒（`8a954c6`）**
   - `src/research-model.js` 新增纯函数 `compassReviewReminder(logOrDate, todayYmd)`，严格校验公历日期并输出 `none`/`invalid`/`overdue`/`today`/`soon`/`scheduled` 状态。
   - `src/app.js` / `src/research.css` 在 `#cp-log-reminder` 与折叠状态 chip `#cp-log-summary-chip` 展示纯本地只读复盘提醒（明确「不构成交易建议」）。
   - 新增单测：`tests/research-model.test.js`（`A-06 compassReviewReminder...`）与 `tests/view-guard.test.js`（`A-06 compassLogHtml...`）。
3. **本机隔离回归补测 `B-38` / `B-04` / `C-10` / `C-13`（`2cf9870`）**
   - `B-38`：`core::research_cmd::tests::b38_save_and_export_return_clear_errors_without_corrupting_existing_files_on_write_failure`（目录被文件占用 + 目标路径被目录占用，验证可读中文报错、零 `.tmp` 残留、既有研报完好）。
   - `B-04`：`core::data::cache::b04_cache_clock_tests::b04_preclose_and_intraday_target_day_cache_refetch_and_retry_window`（隔离日历 + 盘前 10:30 命中缓存不重抓 + 收盘后 15:30 节流窗口返回 stale + 超窗重抓原子落盘）。
   - `C-10`：`ai_response_tests::c10_controlled_loopback_ai_mock_handles_success_bad_json_http_500_timeout_and_hides_key`（真实本地 loopback TCP 模拟服务端覆盖 200 成功、坏 JSON、HTTP 500、读取超时且绝不泄露 API Key；生产 `ai_request` 仍严格拦截 `127.0.0.1`）。
   - `C-13`：`scripts/smoke_release.ps1` 新增真实 `--serve` 中途停机断连探针（`SERVE_STOPPED_REFUSED_OK`）、同 `--data-dir` 锁释放重启、旧 token 返回 `401`（`SERVE_RESTART_OLD_TOKEN_401_OK`）与新 token 恢复读取先前 CAS 持仓（`SERVE_RESTART_RECOVERY_OK`）。

## 2. 全量隔离门禁结果

在隔离 `$env:APPDATA`（`src-tauri\target\test-tmp\batch2-appdata`，测后清理；未触碰真实 `%APPDATA%\ashare-quant`）下执行：

```powershell
powershell -NoProfile -NonInteractive -ExecutionPolicy Bypass -File scripts\test.ps1 -Smoke -NodePath "<local-node-path>"
```

- **退出码**：`0`（耗时 1m7s）
- **版本与合规守卫**：`check_versions.ps1` `OK`、`CARGO_PROFILE_GUARDS_OK`、`NO_HIDDEN_POWERSHELL_OK`、`LICENSE_COMPLETENESS_OK`、`PATH_GUARD_OK`、7/7 安装器自检通过
- **Rust**：`clippy -D warnings` 0 警告；`shisui` **598 passed / 0 failed / 1 ignored** + `shisui-setup-helper` **16 passed / 0 failed**（合计 **614 passed**）
- **前端与 Node**：11 个 `node --check` + 10 个套件合计 **216 passed / 0 failed**
- **运行入口冒烟**：`SMOKE_EXE` `src-tauri\target\debug\shisui.exe`（SHA-256 `8c8e5a695768726a23c801d029da5557290f7f1edf8789ffaccbab7f38ba1d71`），输出 `VERSION_INFO_OK 1.5.3`、`SERVE_STOPPED_REFUSED_OK`、`SERVE_RESTART_OLD_TOKEN_401_OK`、`SERVE_RESTART_RECOVERY_OK`、`SMOKE_OK`、`TEST_OK`

## 3. 限定与 NOT_RUN 说明

- `B-04` 为隔离可控时钟与真实缓存目录入口测试，不含公网盘中实盘联调。
- `C-10` 为受控本地 loopback 模拟回包测试，不含真实付费公网 AI 接口联调。
- 真实 Tauri/WebView2 GUI 截图与隔离 Windows VM 安装/升级/卸载矩阵仍为 `NOT_RUN`。
