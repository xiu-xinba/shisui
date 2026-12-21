# 1.6.0 数据层收口批验收报告（A-13 / A-14 / A-17 / A-20 契约，2026-12-21）

- 验收日期：2026-12-21（Asia/Shanghai）
- 基线版本：`1.5.3`（`installer/version.4th = 0`，未改版本、未触碰 `Cargo.toml`/`Cargo.lock`、未触碰真实 `%APPDATA%\ashare-quant`）
- 对应台账：`docs/acceptance/shisui/backlog-ledger-2026-12-16/report.md`（`A-13`、`A-14`、`A-17` 关闭为已覆盖；`A-20` 落地统一契约/守卫/审计但因 12 个行情/宏观源仍缺上游历史 `published_at` 时间戳而诚实保持开放）

---

## 1. 交付范围与实现证据

### 1.1 `A-13` 统一多源 Reconcile 契约与冲突台账
- 源码：`src-tauri/src/core/reconcile.rs`（注册于 `core/mod.rs`）
- 能力：
  - 按数据集定义 `ToleranceSpec::default_for(DatasetId)`（指数/ETF 收盘 0.1% 相对容差、PE/PB 1% 相对容差、股息率/10Y 国债 2bp 绝对容差、ETF 净值 1e-4 绝对容差）。
  - `reconcile_observations()` 严格按 `(priority ASC, source_id ASC)` 选主，**任何策略下均禁止平均冲突值**；超容差支持 `ConflictPolicy::Reject`（返回 `None` + `MULTI_SOURCE_CONFLICT`）与 `ConflictPolicy::PreferPrimaryWithAlert`（保留主源 + `MULTI_SOURCE_CONFLICT_PRIMARY_USED`）。
  - 持久化冲突台账 `<data_dir>/reconcile_conflicts.json`（原子写入、按 `(dataset, symbol, date, field)` 去重更新、上限 200 条）；`summarize_conflicts_at()` 只读汇总且损坏台账返回显式 `CONFLICT_LEDGER_CORRUPT` 不 panic。
- 单元测试（4 项）：`within_tolerance_picks_highest_priority_and_never_averages`、`beyond_tolerance_reject_policy_refuses_value_and_records_conflict`、`prefer_primary_policy_keeps_primary_without_averaging_and_alerts`、`conflict_ledger_persists_deduplicates_and_reports_corrupt_file`。

### 1.2 `A-20` 统一 PIT（`published_at`）契约登记与可观测守卫
- 源码：`src-tauri/src/core/pit.rs`
- 能力：
  - `check_pit_visibility(published_at, trade_date, knowledge_cutoff, strict)` 统一执行 `trade_date <= cutoff` 与 `published_at <= cutoff`；严格模式下缺少 `published_at` 返回 `RejectedMissingPit(PUBLISHED_AT_MISSING)`，实盘模式下返回 `VisibleUnverified(HISTORICAL_AVAILABILITY_UNVERIFIED)`。
  - `pit_audit_summary_at(data_dir)` 覆盖 `DatasetId::all()` 全部 18 个数据集并联动 SQLite v3 覆盖起点（`financial_coverage_start` / `index_constituent_coverage_start`），诚实区分 `verified`（公告/SSE 份额）、`partial`（schema v3 财报/当前成分权重/MA200 广度）与 `unverified`（12 个缺上游历史发布时间戳的行情/估值/宏观数据集）。
- 单元测试（2 项）：`pit_visibility_enforces_cutoff_and_strict_missing_rejection`、`pit_audit_summary_covers_all_datasets_honestly`。
- 边界声明：`A-20` 保持「仍开放」，待外部行情/宏观/估值源具备真实历史 `published_at` 后再关闭。

### 1.3 `A-14` 完整数据健康页（后端全矩阵 + 前端模型与设置页渲染）
- 源码：
  - `src-tauri/src/core/raw_archive.rs`：新增只读 `summarize_at(root)` 统计完整 `.bin`+`.meta.json` 对数、孤儿文件数、字节占用、来源/数据集数与日期范围（不暴露 URL/请求头/凭据）。
  - `src-tauri/src/core/pack_cmd.rs`：`DataHealth` 扩展 `raw_archive`、`conflicts`、`quality_failures`（聚合 Pack 无效、来源缺失/过期、SQLite 降级/熔断、raw 孤儿文件、多源冲突与台账损坏）、`pit_summary` 与 `etl_status`，提供可注入路径的 `enrich_data_health_at()` 并在 `get_data_health_blocking()` 接入。
  - `src/research-model.js`：`packHealthView()` 兼容旧结构并映射新增 5 项健康子对象。
  - `src/app.js`：`packHealthHtml()` 在「设置 → 数据与缓存 → 数据健康」中以纯文本转义展示摘要与折叠明细（Raw 归档、冲突台账、PIT 覆盖、增量 ETL 状态与质量告警列表）。
- 单元测试：Rust `summarize_at_counts_pairs_orphans_bytes_and_date_span`、`enrich_data_health_populates_raw_conflicts_quality_failures_pit_and_etl`；Node `A-14 packHealthView maps raw_archive, conflicts, quality_failures, pit_summary, and etl_status`。

### 1.4 `A-17` 交易日历驱动的增量 ETL（opt-in `--sync-incremental`）
- 源码：`src-tauri/src/core/etl.rs`、`src-tauri/src/cli.rs`、`scripts/smoke_release.ps1`
- 能力：
  - `plan_incremental_etl_at()` 基于 `TradingCalendar::load_years` 与 `ShisuiDb::list_watermarks()` 生成增量计划：休市日（`DayStatus::Closed`）默认 `skipped_closed` 零联网；未覆盖年份按工作日兜底并显式注明；已追平目标交易日且无失败的数据集自动 `skip_up_to_date`；上次失败或落后数据集调度 `due`（含 `ETL_MAX_RETRIES = 2`）；**公告 `Announcements` 永不进入默认队列**。
  - CLI `--sync-incremental` 强制隔离 `--data-dir`（除非显式 `--allow-real-data-dir`），支持 `--dry-run` / `--date YYYY-MM-DD` / `--force`，原子落盘 `<data_dir>/reports/etl_incremental_last.json` 供数据健康页展示。
  - 纯函数 `morning_etl_task_args(exe_path, "08:45")` 校验并生成 opt-in 08:45 计划任务参考参数，**绝不默认创建 Windows 计划任务**。
- 测试与真实进程探针：
  - Rust 4 项单测（`etl::tests::*`）+ CLI 分类/解析单测（`cli::tests::sync_research_and_import_modes_classify_before_report`）。
  - `scripts/smoke_release.ps1` 新增真实二进制离线探针：`ETL_DRY_RUN_CLOSED_OK`（`2026-01-01` 休市跳过 `due=0`）与 `ETL_DRY_RUN_TRADING_OK`（`2026-12-21` 交易日 `due=6` 且落盘 `reports/etl_incremental_last.json`）。

---

## 2. 隔离全量门禁结果

在隔离 `$env:APPDATA` 下运行 `scripts/test.ps1 -Smoke` 全部通过（临时目录已清理）：
- 静态与安装器守卫：`check_versions.ps1` OK、`CARGO_PROFILE_GUARDS_OK`、`NO_HIDDEN_POWERSHELL_OK`、`LICENSE_COMPLETENESS_OK`、7 项安装器自检 + `PATH_GUARD_OK`
- `cargo clippy --offline --locked --all-targets -- -D warnings`：0 警告
- Rust 单测：`shisui` **612 passed / 0 failed / 1 ignored** + `shisui-setup-helper` **16 passed / 0 failed**（合计 **628 passed / 0 failed / 1 ignored**）
- Node 前端测试：11 项 `node --check` + 10 套件合计 **217 passed / 0 failed**
- 真实二进制冒烟：`SMOKE_EXE` SHA-256 `5a87881110b76ff80f0d332a2b68895313d9cf3b836cf12aff63c144e592c4d4`，新增 `ETL_DRY_RUN_CLOSED_OK` / `ETL_DRY_RUN_TRADING_OK` 与既有全项探针通过，**`SMOKE_OK`** / **`TEST_OK`**

---

## 3. NOT_RUN 与未收口边界（诚实保留）

- **真实 Tauri/WebView2 GUI 视觉复核**（数据健康页新明细折叠区渲染与交互）：随 `B-10` 留 `NOT_RUN`。
- **`--sync-incremental` 实盘公网执行**（非 `--dry-run`）：本轮仅验证隔离离线 `--dry-run` 真实进程与单测，公网联机同步留待授权网络窗口执行。
- **1.6.0 仍未完成项**（`docs/PLAN.md` §8 1.6.0 保持 `[ ]`）：历史 PIT 成分官方源、12 个行情/估值/宏观数据集的上游历史 `published_at`（`A-20`/`B-07`）、SZSE 官方份额（`A-11`）、全市场 A 股广度、ChinaBond/CNI/基金官网扩展源（`A-08`/`A-09`/`A-10`）与 §2.8 正式总签收（`A-15`）。
