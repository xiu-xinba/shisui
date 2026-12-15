# 拾穗修复批（2026-12-16）验收记录

> 状态：实施与本地验证完成（2026-12-16）；**未发布**。1.5.0.2 发布准备/构建/发布等待用户明确指示；未 push、未 publish、未建 tag/Release、未改版本号。
> 约定：只记录本轮实际执行并有输出的检查；未执行项明确标 NOT_RUN。各提交均在本地 `main`，当前领先 `origin/main`。

## 批次总览

| 项 | 提交 | 主要改动 | 验证结果 |
|---|---|---|---|
| T2 / CLI-01 | `1eb37b1` | `src-tauri/src/cli.rs`（`HeadlessInvocation` / `classify_headless_args`）、`src-tauri/src/main.rs`（仅调用 `cli::run_if_headless`） | 新增 10 个分类单测；`cargo test` 509 passed / 1 ignored；TEST_OK / SMOKE_OK |
| DATA-01 | `17d2428` | `src-tauri/src/core/data.rs`（`DataOrigin::Sqlite`、`Cached.active_source`、route-aware 缓存与 K 线）、`src-tauri/src/core/pack_cmd.rs`、`src/research-model.js`、`tests/research-model.test.js` | 3 个数据回归测试 + Node 断言；512 passed / 1 ignored；TEST_OK / SMOKE_OK |
| DATA-06 | `053107f` | `src-tauri/src/core/source_registry.rs`（移除占位源；`CircuitBreaker` 按 `(DatasetId, source)` 隔离）、`src-tauri/src/core/pack_cmd.rs` | 按数据集熔断隔离测试 + 全数据集源名单 golden 测试；513 passed / 1 ignored；TEST_OK / SMOKE_OK |
| DATA-02 | `e463cdc` | `src-tauri/src/core/research.rs`（`compute_multi_period_quality` 先过滤年报） | 2 个回归测试（年报/仅季报/空序列）；515 passed / 1 ignored；TEST_OK / SMOKE_OK |
| DATA-03 | `dee28fc` | `src-tauri/src/core/valuation.rs`（`valuation_scissors_detail_from_series` / `valuation_scissors_from_series`）、`src-tauri/src/core/data.rs`、`src-tauri/src/core/compass/analysis/real_data.rs` | 同日可用 PE 严格性测试（-1 哨兵/日期不同/过期/样本不足/缺一侧）；516 passed / 1 ignored；TEST_OK / SMOKE_OK |
| DATA-04 | `c9f78d9` | `src-tauri/src/core/db.rs`（`validate_stock_financial_disclosed_at` 整包预检）、`src-tauri/src/core/financial_fetch.rs`（在线/DB 同走 `filter_as_of(eval_date,false)`） | Pack 拒绝/合法导入、未来披露过滤、固定 eval 注入；518 passed / 1 ignored；TEST_OK / SMOKE_OK |
| DATA-05 | `0644485` | `src-tauri/src/core/db.rs`（schema v2、`VACUUM INTO` 备份、整行 UPSERT）、`src-tauri/src/core/financial_fetch.rs`（四表不完整不落库）、本记录 | 迁移/去重/备份/幂等/too-new/partial 等测试；524 passed / 1 ignored；隔离真实库副本演练见下；TEST_OK / SMOKE_OK |
| CONTRACT-01 | `774f921` | `src/ai-providers-model.js`（`draftFromProvider` / `discardDraft`）、`src/app.js`（`discardAiDraft`、确认放弃时调用并重绘）、`tests/ai-providers-model.test.js` | 2 个新增纯模型测试（该文件 13 passed）；JS 语法检查；全量门禁 TEST_OK / SMOKE_OK；未做 DOM E2E（NOT_RUN） |
| TEST-01 | `aa0e197` | `tests/contract-sync.test.js`（纯 `analyzeContract` + 内存快照）、`tests/contract-allowlist.json` | 反向注册闭包、allowlist 过期/掩盖校验、删注册/假调用内存变异；契约套件 11 passed；全量门禁 TEST_OK / SMOKE_OK |
| CONTRACT-02 | `8ab2d5c` | `tests/contract-sync.test.js`（仅测试侧） | 注释/字符串/模板/正则感知扫描、动态 invocation 报错、Rust 注释剥离、括号配对对象键、内联脚本；契约套件 16 passed；全量门禁 TEST_OK / SMOKE_OK |
| TEST-04 | `caa9be0` | `scripts/check_cargo_profile_guards.ps1`、`scripts/test.ps1`、`.github/workflows/ci.yml`、`src-tauri/Cargo.toml`（注释） | 四段 `debug=false` 守卫；隔离副本缺失/改 true 退出 1；门禁输出 `CARGO_PROFILE_GUARDS_OK`；TEST_OK / SMOKE_OK |
| DOC-01 | 本次文档提交 | `README.md`、`docs/PLAN.md`、`docs/acceptance/shisui/1.5.0.1/report.md`、本记录 | 仅文档；不改变测试/版本号/发布状态 |

## 关键实现位置（当前工作树行号）

- T2 / CLI-01：`src-tauri/src/cli.rs:198`（`HeadlessInvocation`）、`:215`（`classify_headless_args`）、`:247`（`run_if_headless`）；`src-tauri/src/main.rs:1595`。
- DATA-01：`src-tauri/src/core/data.rs:23`（`DataOrigin`）、`:45`（`Cached`）、`:1603`（`cached_json_in_route`）、`:1727`（`cached_json_route_with`）；`src-tauri/src/core/pack_cmd.rs:102`；`src/research-model.js:328`、`:598`。
- DATA-06：`src-tauri/src/core/source_registry.rs:237`（注释与 `CircuitBreaker`）、`:248`（`is_open(dataset, source_id, now)`）、`:367`（`route_at`）；占位源移除在同一注册表文件。
- DATA-02：`src-tauri/src/core/research.rs:602`、`:615`（只保留 `-12-31` 年报）、`:637`（`NO_ANNUAL_REPORTS_AS_OF`）。
- DATA-03：`src-tauri/src/core/valuation.rs:539`、`:549`、`:580`；`src-tauri/src/core/data.rs:4517`；`src-tauri/src/core/compass/analysis/real_data.rs:1907`。
- DATA-04：`src-tauri/src/core/db.rs:1237`（披露日校验）、`:1282` / `:1446`（导入前/写入路径）、`:1461`（整行 UPSERT）；`src-tauri/src/core/financial_fetch.rs:538`、`:555`。
- DATA-05：`src-tauri/src/core/db.rs:14`（`CURRENT_SCHEMA_VERSION = 2`）、`:275`（迁移入口）、`:283`（`backup_before_v2`）、`:304`（`migrate_v2`）、`:369`（`stock_financials_v2`）、`:920`（UPSERT）；`src-tauri/src/core/financial_fetch.rs:390`（`require_complete_statements`）、`:446`。
- CONTRACT-01：`src/ai-providers-model.js:132`（`draftFromProvider`）、`:144`（`discardDraft`）；`src/app.js:401`（`confirmLeaveAiDirty`）、`:4293`（`aiDraftFromProvider`）、`:4298`（`discardAiDraft`）；`renderAiPackagePanel` 在 `src/app.js:4559`，无条件 `aiDirty=false` 已移除。
- TEST-01：`tests/contract-sync.test.js:614`（`analyzeContract`）；真实快照与顶层测试读取只发生在 `loadContractSnapshot` 及脚本加载阶段（约定见文件头）。
- CONTRACT-02：`tests/contract-sync.test.js:106`（`stripJsComments`）、`:206`（`maskJsNonCode`）、`:291`（`stripRustComments`）、`:380`（`extractInlineScripts`）、`:401`（`scanFrontend`）、`:535`（`extractObjectKeys`）。
- TEST-04：`scripts/check_cargo_profile_guards.ps1:13`（`param`）、`:30`（`$requiredSections`）、`:69`（`CARGO_PROFILE_GUARDS_OK`）；`scripts/test.ps1:130`；`.github/workflows/ci.yml:46`。

## 最终门禁与测试（2026-12-16）

- 全量门禁命令：`powershell -NoProfile -ExecutionPolicy Bypass -File scripts/test.ps1 -Smoke -NodePath "C:\Users\31948\.dsh\dsh-runtimes\dsh-next-primary-runtime\dependencies\node\bin\node.exe"`（在本次文档提交前运行，退出码 0）。
- 关键输出：`CARGO_PROFILE_GUARDS_OK`；安装器/发布链自检各项 `*_SELFTEST_OK`；`test result: ok. 524 passed; 0 failed; 1 ignored; 0 measured; 0 filtered out`；`SMOKE_OK`；`TEST_OK`。
- 前端 Node 套件合计：`node --test tests/*.test.js` → `tests 183`、`pass 183`、`fail 0`（`duration_ms 627.5639`）。其中 `contract-sync.test.js` 16 项、`ai-providers-model.test.js` 13 项。
- TEST-04 隔离副本验证（测试副本不写回仓库，当前仓库 profile 配置未改）：`profile.dev.package.ring` 缺失 → `CARGO_PROFILE_GUARDS_FAILED: profile.dev.package.ring (missing debug=false)`、退出 1；`profile.test.package.libsqlite3-sys` 的 `debug=true` → 退出 1；同段缺失 → 退出 1；当前 `src-tauri/Cargo.toml` → `CARGO_PROFILE_GUARDS_OK`、退出 0。
- TEST-01 / CONTRACT-02 的内存变异只在 Node 进程内替换字符串，不改仓库文件；覆盖删 `commands::get_etf_metrics` 注册、假前端调用、注释/字符串/模板/正则伪调用、动态 invocation、被注释的注册、内联 script、缩进变化等。

## DATA-05：v1 → v2 迁移隔离演练（2026-12-16）

**环境与边界**
- 新程序：`src-tauri/target/debug/shisui.exe`（由 `scripts/test.ps1 -Smoke` 构建，包含当前 DATA-05 工作树改动）。
- 旧程序：从 `dist/Shisui-Setup-1.5.0.1.exe` 解出的 `Shisui.exe`；`--version-info` 输出 `1.5.0.1`（文件版本资源 `1.5.0`）。
- 隔离目录：`target/manual-migration/`（被 `.gitignore` 忽略）。**未对真实 `%APPDATA%\ashare-quant\shisui.db` 执行迁移或写入。**

**真实库副本**
- 只读检查原库：1,875,968 B、`schema_migrations=[1]`、`integrity_check=ok`、`stock_financials` 主键三列 `(stock_code, period_end, report_type)`、0 行、`sync_watermark` 15 行。
- 复制 `shisui.db`（及当时的 `-wal`/`-shm`，`-wal` 为 0 B）到 `target/manual-migration/data-new/`。
- 仅在副本中用 Python sqlite3 加入 5 行旧格式测试财报，覆盖迁移分支：两个报告期各有 `annual`/`年报`、`q3`/`三季报` 不同披露版本，以及 1 条 `disclosed_at == period_end` 的旧回填行。该 5 行不是真实用户数据。

**新程序迁移结果**
- 以 `shisui.exe --serve --data-dir <隔离目录> --web-dir src --port 0` 打开副本，输出 `SHISUI_SERVE_READY`（隔离端口）后停止进程；这是新程序的 `maybe_seed_db_at → ShisuiDb::open_at → migrate` 路径。
- 只读检查副本：`schema_migrations=[1,2]`、`PRAGMA integrity_check=ok`、主键 `[stock_code, period_end]`、`sync_watermark=15`。
- `stock_financials` 剩 3 行：`2023-12-31 | annual | "" | 300.0`、`2024-12-31 | annual | 2025-04-10 | 110.0`、`2025-09-30 | q3 | 2025-10-30 | 210.0`。
- 备份 `shisui.db.pre-v2.bak` 存在（1,826,816 B）；只读检查备份：`schema_migrations=[1]`、旧三列主键、5 行、`integrity_check=ok`。

**旧版 1.5.0.1 兼容与回滚**
- 旧 1.5.0.1 `Shisui.exe --serve` 在已迁移的 v2 副本上成功输出 `SHISUI_SERVE_READY`（可打开/读取；未进行 UI 交互）。
- 在已迁移副本上直接执行旧版 `ON CONFLICT(stock_code, period_end, report_type)` 的 UPSERT SQL（模拟旧二进制写路径，serve 不暴露 `save_financial_report`），SQLite 返回 `ON CONFLICT clause does not match any PRIMARY KEY or UNIQUE constraint`；回滚事务后行数仍为 3。
- 按文档步骤回滚：停止进程，删除副本 `shisui.db`/`shisui.db-wal`/`shisui.db-shm`，用 `shisui.db.pre-v2.bak` 覆盖 `shisui.db`。只读检查恢复为 `schema_migrations=[1]`、旧三列主键、5 行、`integrity_check=ok`。

**未覆盖 / NOT_RUN**
- 真实用户 `%APPDATA%` 库尚未用新版本直接打开；真实用户库 `stock_financials` 目前为 0 行。
- 旧版二进制经由 UI/命令写 `stock_financials` 的路径未通过桌面壳执行；上条为等价 SQL 的写入拒绝验证。

## 未执行 / NOT_RUN（整批）

- **真实 UI/桌面壳**：CONTRACT-01 的“确认放弃”三条入口（主题切换、设置分区切换、页面导航）与新建草稿/取消确认/DOM 表单回显未做自动化或人工点击 E2E；仅有纯模型测试、JS 语法检查与全量门禁。桌面壳、NSIS 安装/升级/卸载、第二 Windows 用户、真实在线数据源、真实 UI 点击均未执行（NOT_RUN）。
- **在线与真实数据**：所有数据源路由/财报/估值测试均为离线夹具或隔离 SQLite 副本，未请求真实在线源；真实 `%APPDATA%` 库未写入。
- **发布链**：未改版本号；未构建 1.5.0.2 安装包；未运行 release smoke 的 1.5.0.2 版本；未生成/修改本地更新源或签名；未 push、未建 tag/Release、未 publish。
- **CI**：`.github/workflows/ci.yml` 已加入 TEST-04 step，但本轮未 push 触发 GitHub Actions，也未在远端验证该 YAML 的实际运行结果；仅本地运行了同一守卫脚本与全量门禁。
- **契约范围**：TEST-01 / CONTRACT-02 仅覆盖命令名集合与调用字面量；参数类型/返回结构契约、函数签名级校验未实现（待办）。
- **1.5.0.1 历史发布**：见 `docs/acceptance/shisui/1.5.0.1/report.md`；其 CI/GitHub Release/安装器签名等未在本轮联网复验。
