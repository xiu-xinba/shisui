# 拾穗私人投顾与多 CLI Agent 接入（M1）实现计划

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 为拾穗（Tauri 2 + Rust + 原生 HTML/CSS/JS）交付 M1 私人投顾底座：CC Switch 式多 CLI 引擎一键安装与受管常驻托管（默认 OpenCode + 强制只读沙箱，支持 OMP、自定义 CLI 含 DSH 预设及内置 API 兜底）、独立可复用 `shisui-advisor` 插件与 4 套风格库（含李大霄书籍稳健价值风与新手白话风）、以及「每日深度研报 + 多轮私人投顾追问」双核工作台。

**Architecture:** Rust 侧按职责拆分为四个聚焦模块：`advisor_profile`（SQLite v4 画像/引擎配置/会话存储）、`advisor_context`（只读脱敏事实包与旧算法 `advisory_only` 标注）、`advisor_runtime`（声明式 CLI 注册表、纯 Rust SHA-256 校验下载/离线导入、隔离配置同步、Windows Job Object 常驻托管与多引擎统一流式执行）、`advisor_session`（会话编排、取消/超时与同日并发锁）。前端新增纯 UMD 模型 `src/advisor-model.js`，在「每日研判」落地宽屏双栏/窄屏双页签工作台，并在「设置 → 服务与数据」新增「投顾引擎与画像」控制面。

**Tech Stack:** Rust (Tauri 2, `rusqlite`, `ureq`, `zip` 9.5.1 已锁定, `tokio`, `hyper`, `sha2`, 原生 Win32 Job Object FFI), Vanilla JS (UMD models + `app.js`), Node `node:test`, PowerShell 5.1 门禁脚本。

**Spec:** `docs/superpowers/specs/2026-12-25-shisui-advisor-agent-design.md`

## Global Constraints

- 严格遵守离线锁依赖构建：`cargo clippy --offline --locked --all-targets -- -D warnings` 与 `cargo test --offline --locked` 必须全绿；不得引入未在 `Cargo.lock` 缓存的外部 crate（`zip 9.5.1` 已在 `Cargo.lock` 中）。
- 零隐藏 PowerShell：所有 CLI 子进程调用与下载/解压必须纯 Rust 原生实现，通过 `scripts/check_no_hidden_powershell.ps1`。
- 许可证与合规完整：所有内置风格与研报模板必须保留「依据公开著作方法论框架推演，不代表李大霄本人观点，不构成投资建议」；不输出具体买卖/仓位指令；`scripts/check_licenses.ps1` 全绿。
- 严格安全与数据边界：
  - OpenCode 受管模式通过隔离配置强制锁定 `bash/edit/write: deny` 且不修改用户全局 `~/.config/opencode/`；
  - 任何 CLI 工作目录锁定在 `%APPDATA%\ashare-quant\agent-workspaces\sessions\<id>\`，绝不指向真实数据目录；
  - `--serve-web` 放行投顾研报生成、多轮追问、画像/风格编辑与已装引擎切换；`install_advisor_engine` / `import_advisor_engine_local` / `uninstall_advisor_engine` / `pick_advisor_engine_file` 保持桌面端专有并由 `serve.rs` 硬拒绝；
  - 错误信息与日志严禁打印 API Key 或真实本机敏感路径。
- 渲染与契约门禁：所有新增前后端命令满足 `tests/contract-sync.test.js` 双向闭环（含 `web-adapter.js` demo 处理器或 `UNSUPPORTED`），所有新只读区与表单区遵守 `view-guard.js` 边界与 `aria-disabled` 焦点保留规范。
- 隔离测试原则：所有测试与冒烟均使用临时目录，严禁触碰真实 `%APPDATA%\ashare-quant`。

## Review Focus

1. **隐私脱敏泄漏绝对金额**：当 `share_absolute_amounts = false` 时，即使持仓包含真实 `shares`/`cost` 和市值，序列化写入隔离目录的 `context.json` 中不得出现任何绝对金额或份额数值（由 Task 3 测试锁定）。
2. **第三方 CLI 下载包篡改或损坏**：在线安装遇到官方 `checksums` SHA-256 不匹配、路径穿越 zip 条目（Zip Slip `../`）或假二进制 `--version` 失败时，必须中止安装且不破坏受管目录中已有的可用版本（由 Task 5 测试锁定）。
3. **二级外部 CLI 未经风险确认被静默执行**：未设置 `external_cli_risk_accepted = true` 时调用 `omp` 或 `custom_cli` 必须由 Rust 后端直接拒绝，不可仅靠前端弹窗拦截（由 Task 5 测试锁定）。
4. **常驻引擎崩溃/取消/主进程退出遗留僵尸进程**：取消正在执行的 CLI 进程或释放 `JobObjectGuard` 时，子进程必须被立即终止，不得阻塞或遗留后台进程（由 Task 5 测试锁定）。
5. **同一日期研报并发生成或换风格重跑丢失底账**：同一交易日并发触发两次 `generate_advisor_daily_report` 时后发请求被互斥拦截；换风格重跑时 `<!-- shisui-facts-anchor -->` 之后的客观底账必须原样保留；旧版无锚点报告必须正常读取展示（由 Task 4 与 Task 6 测试锁定）。

---

## File Structure Map

| 文件 | 职责 |
| --- | --- |
| `src-tauri/src/core/db.rs` | SQLite Schema v3 → v4 幂等迁移（`advisor_config` / `advisor_sessions` / `advisor_messages`） |
| `src-tauri/src/core/advisor_profile.rs` | 投资者画像、引擎配置、自定义风格文件安全 CRUD、会话与消息持久化 |
| `plugins/shisui-advisor/*` | 独立可复用 OpenCode 只读工具插件、4 套内置顾问风格 Markdown、研报/盲区提示词模板 |
| `src-tauri/src/core/advisor_context.rs` | 只读上下文装配（客观事实 + 脱敏开关 + 4 项纪律承诺 + 旧算法 `advisory_only` + 近 5 期摘要）与原子写入 |
| `src-tauri/src/core/report.rs` | `<!-- shisui-facts-anchor -->` 锚点合入/拆分、合规声明硬校验、周末/盘中最近交易日解析与 `--report` 可选 AI 降级 |
| `src-tauri/src/core/advisor_runtime.rs` | 声明式引擎注册表（OpenCode/OMP/custom_cli/builtin_api）、探测、纯 Rust SHA-256 下载/离线导入、隔离配置、Job Object 托管与统一流式执行 |
| `src-tauri/src/core/advisor_session.rs` | 运行态会话管理器、事件广播器（Tauri Event + SSE 共享）、取消令牌与按日生成互斥锁 |
| `src-tauri/src/commands.rs`, `main.rs`, `serve.rs` | 命令分发注册、桌面专有路径授权、`GET /api/advisor-stream` 鉴权 SSE 与 `serve.rs` 桌面专有拦截 |
| `src/advisor-model.js`, `src/layout-model.js` | 前端纯模型（研报锚点切分、流式状态归约、引擎状态徽标、安全消息渲染）与设置导航项 |
| `src/app.js`, `src/index.html`, `src/layout.css`, `src/web-adapter.js`, `src/web-fixtures.js` | 每日研判双核工作台、设置页「投顾引擎与画像」、demo 适配与响应式样式 |
| `tests/advisor-plugin.test.js`, `tests/advisor-model.test.js` | 插件只读工具与前端纯模型自动化测试 |

---

### Task 1: SQLite Schema v4 与投顾配置/画像/会话存储 (`core::advisor_profile`)

**Files:**
- Modify: `src-tauri/src/core/db.rs`（`CURRENT_SCHEMA_VERSION: 3 -> 4` 及 v4 迁移建表）
- Create: `src-tauri/src/core/advisor_profile.rs`
- Modify: `src-tauri/src/core/mod.rs`（导出 `pub mod advisor_profile;`）

**Interfaces:**
- Consumes: `core::db::ShisuiDb::open_at(dir: &Path)`, `core::store::write_atomic`
- Produces:
  - Structs: `AdvisorConfig`, `InvestorProfile`, `EngineUserPref`, `AdvisorStyleInfo`, `AdvisorSessionRow`, `AdvisorMessageRow`
  - Functions: `load_advisor_config_at(dir: &Path) -> Result<AdvisorConfig, String>`, `save_advisor_config_at(dir: &Path, cfg: &AdvisorConfig) -> Result<AdvisorConfig, String>`, `list_styles_at(dir: &Path) -> Result<Vec<AdvisorStyleInfo>, String>`, `save_custom_style_at(dir: &Path, id: &str, name: &str, desc: &str, body: &str) -> Result<AdvisorStyleInfo, String>`, `delete_custom_style_at(dir: &Path, id: &str) -> Result<(), String>`, `create_session_at(...)`, `list_sessions_at(...)`, `append_message_at(...)`, `list_messages_at(...)`, `delete_session_at(...)`

- [ ] **Step 1: Write failing Rust tests in `src-tauri/src/core/advisor_profile.rs`**

编写单元测试覆盖：
1. `schema_v4_migration_is_idempotent_and_preserves_defaults`：空库迁移后 `load_advisor_config_at` 返回默认引擎 `"opencode"`、默认风格 `"lidaxiao-value"`、`share_absolute_amounts == false`、`allow_web_search == true`、`scheduled_task_use_advisor == false`；重复打开数据库不报错。
2. `custom_style_id_rejects_traversal_and_builtin_overwrite`：`save_custom_style_at` 拒绝 `"../evil"`、`"lidaxiao-value"`（内置不可删改覆盖）与空正文；合法 slug `"my-dividend-style"` 可保存、列举并删除。
3. `advisor_session_and_message_lifecycle_supports_null_report_date`：支持创建 `report_date: None`（无研报即时追问）与 `Some("2026-12-25")` 会话，按时间顺序读写消息，删除会话级联清理消息。

- [ ] **Step 2: Run targeted Rust test to verify failure**

Run: `cd src-tauri && cargo test --offline --locked advisor_profile`
Expected: FAIL（模块或符号未定义）

- [ ] **Step 3: Implement SQLite v4 migration in `src-tauri/src/core/db.rs` and `src-tauri/src/core/advisor_profile.rs`**

- 在 `src-tauri/src/core/db.rs` 将 `CURRENT_SCHEMA_VERSION` 升至 `4`，在幂等迁移分支中创建：
  - `advisor_config (id INTEGER PRIMARY KEY CHECK (id = 1), config_json TEXT NOT NULL, updated_at TEXT NOT NULL)`
  - `advisor_sessions (id TEXT PRIMARY KEY, report_date TEXT, engine_id TEXT NOT NULL, external_session_id TEXT, style_id TEXT NOT NULL, title TEXT NOT NULL, created_at TEXT NOT NULL, updated_at TEXT NOT NULL)`
  - `advisor_messages (id TEXT PRIMARY KEY, session_id TEXT NOT NULL REFERENCES advisor_sessions(id) ON DELETE CASCADE, role TEXT NOT NULL, content TEXT NOT NULL, meta_json TEXT, created_at TEXT NOT NULL)` 及索引 `idx_advisor_messages_session(session_id, created_at)`。
- 在 `src-tauri/src/core/advisor_profile.rs` 实现上述类型与持久化函数；内置 4 套风格元数据与 Markdown 正文通过 `include_str!("../../../plugins/shisui-advisor/styles/...")` 引用（Task 2 落地文件前可先放占位并在 Task 2 接通，或按顺序先放内置样式常量后由 Task 2 统一接 `include_str!`——为保持每步独立可编译，Task 1 先定义内置样式加载接口，Task 2 落地插件文件并切 `include_str!`）。
- 自定义风格 ID 严格校验 `^[a-z0-9][a-z0-9-]{1,39}$` 且不得与 4 个内置 ID 重名，原子写入 `<data_dir>/advisor_styles/<id>.json`。

- [ ] **Step 4: Run tests and clippy**

Run: `cd src-tauri && cargo test --offline --locked advisor_profile && cargo clippy --offline --locked --all-targets -- -D warnings`
Expected: PASS（0 警告）

- [ ] **Step 5: Commit**

```bash
git add src-tauri/src/core/db.rs src-tauri/src/core/advisor_profile.rs src-tauri/src/core/mod.rs
git commit -m "feat(advisor): add SQLite v4 schema and advisor profile/session storage"
```

---

### Task 2: 独立 `shisui-advisor` 插件与 4 套内置顾问风格包 (`plugins/shisui-advisor/`)

**Files:**
- Create: `plugins/shisui-advisor/plugin.js`
- Create: `plugins/shisui-advisor/styles/lidaxiao-value.md`
- Create: `plugins/shisui-advisor/styles/beginner-mentor.md`
- Create: `plugins/shisui-advisor/styles/balanced-defense.md`
- Create: `plugins/shisui-advisor/styles/macro-cycle.md`
- Create: `plugins/shisui-advisor/prompts/daily-report.md`
- Create: `plugins/shisui-advisor/prompts/blindspot-audit.md`
- Create: `plugins/shisui-advisor/README.md`
- Modify: `src-tauri/src/core/advisor_profile.rs`（切换为 `include_str!` 引用 `plugins/shisui-advisor/styles/*.md`）
- Create: `tests/advisor-plugin.test.js`
- Modify: `scripts/test.ps1`（将 `plugins/shisui-advisor/plugin.js` 加入 `node --check`，将 `tests/advisor-plugin.test.js` 加入 `$nodeTestFiles`）

**Interfaces:**
- Consumes: 隔离会话目录环境变量 `SHISUI_ADVISOR_CONTEXT_FILE`（指向只读 `context.json`）
- Produces:
  - OpenCode 插件导出（兼容 OpenCode 插件入口约定），注册 5 个纯只读工具：`shisui_get_portfolio`, `shisui_get_market_facts`, `shisui_get_legacy_signals`, `shisui_get_history_briefs`, `shisui_get_investor_profile`；
  - 4 套风格 Markdown + 研报/盲区结构提示词模板（Rust 侧经 `include_str!` 编译内嵌并在运行时同步写入隔离工作区 `.opencode/plugins/`）。

- [ ] **Step 1: Write failing Node tests in `tests/advisor-plugin.test.js`**

断言以下行为：
1. 插件导出 5 个只读工具名完全匹配规格；
2. 指向临时 `context.json` 时，5 个工具分别返回对应分区，且 `shisui_get_legacy_signals` 显式保留 `advisory_only: true`；
3. 当 `SHISUI_ADVISOR_CONTEXT_FILE` 未设置、指向不存在文件或超 2 MiB 时返回明确只读错误，绝不抛未捕获异常或写入任何文件；
4. 4 套风格 Markdown 均非空；`lidaxiao-value.md` 明确包含「不代表李大霄本人观点」「不构成投资建议」「估值锚/股债性价比」「盲区」约束；`daily-report.md` 包含全部 6 个章节要求与禁止编造缺失数据的规则。

- [ ] **Step 2: Run Node test to verify failure**

Run: `node --test tests/advisor-plugin.test.js`
Expected: FAIL（插件文件不存在）

- [ ] **Step 3: Author `plugins/shisui-advisor/` assets and connect `include_str!` in `advisor_profile.rs`**

- `plugin.js` 零外部 npm 依赖，仅用 Node 内置 `node:fs` / `node:path`，带文件大小上限（2 MiB）与只读解析；导出 `createShisuiAdvisorTools(contextPath)` 供单测直接调用及 OpenCode 插件默认导出。
- 编写 4 套高质量中文风格 Markdown 与 `daily-report.md` / `blindspot-audit.md` 模板。
- 在 `advisor_profile.rs` 切换 `include_str!` 引用，并在 `scripts/test.ps1` 注册语法与单测项。

- [ ] **Step 4: Run Node & Rust verification**

Run: `node --check plugins/shisui-advisor/plugin.js && node --test tests/advisor-plugin.test.js && cd src-tauri && cargo test --offline --locked advisor_profile`
Expected: PASS

- [ ] **Step 5: Commit**

```bash
git add plugins/shisui-advisor tests/advisor-plugin.test.js src-tauri/src/core/advisor_profile.rs scripts/test.ps1
git commit -m "feat(advisor): add standalone shisui-advisor plugin and 4 advisor style packs"
```

---

### Task 3: 只读上下文装配器与隐私脱敏 (`core::advisor_context`)

**Files:**
- Create: `src-tauri/src/core/advisor_context.rs`
- Modify: `src-tauri/src/core/mod.rs`（导出 `pub mod advisor_context;`）

**Interfaces:**
- Consumes: `core::data::MarketSnapshot`, `core::store::Holding`, `core::data::QuotePoint`, `core::signals::TechView`, `core::app_prefs::discipline()`, `core::report::list_daily_reports_in`, `core::advisor_profile::{AdvisorConfig, AdvisorStyleInfo}`
- Produces:
  - Structs: `AdvisorContextPacket`, `ObjectiveFacts`, `LegacyAlgoReferences` (`advisory_only: bool`), `UserContextBlock`
  - Functions: `build_advisor_context(input: AdvisorContextInput) -> AdvisorContextPacket`, `write_session_context_atomic(session_dir: &Path, packet: &AdvisorContextPacket) -> Result<PathBuf, String>`

- [ ] **Step 1: Write failing Rust tests in `src-tauri/src/core/advisor_context.rs`**

覆盖 Review Focus #1 与数据语义：
1. `privacy_mask_omits_all_absolute_amounts_when_disabled`：`share_absolute_amounts = false` 时，即使持仓有 `shares = 12345.0`、`cost = 3.456`、总市值 `45678.9`，序列化后的 JSON 字符串中 `shares`/`market_value`/`cost_total` 全为 `None`（被 `skip_serializing_if` 省略），绝不包含 `"12345"` 或 `"45678"`，但保留 `weight_pct` 与 `pnl_pct`；开启 `true` 时才包含绝对金额。
2. `missing_and_stale_metrics_never_become_zero`：缺失的温度、成交额、国债收益率输出 `None` + `status: "missing"` / `"stale"`，绝不写 `0.0`。
3. `legacy_algorithms_are_explicitly_marked_advisory_only`：`legacy_algo_references.advisory_only == true` 且包含 `discipline_commitments` 的 4 项布尔值。

- [ ] **Step 2: Run targeted test to verify failure**

Run: `cd src-tauri && cargo test --offline --locked advisor_context`
Expected: FAIL

- [ ] **Step 3: Implement `src-tauri/src/core/advisor_context.rs`**

实现三层上下文结构与 `write_session_context_atomic`（调用 `store::write_atomic` 写入 `session_dir/context.json`），历史研报摘要仅取近 5 期标题与首段摘要（单期上限 400 字，防止上下文膨胀）。

- [ ] **Step 4: Run tests and clippy**

Run: `cd src-tauri && cargo test --offline --locked advisor_context && cargo clippy --offline --locked --all-targets -- -D warnings`
Expected: PASS

- [ ] **Step 5: Commit**

```bash
git add src-tauri/src/core/advisor_context.rs src-tauri/src/core/mod.rs
git commit -m "feat(advisor): add read-only advisor context assembler with privacy masking"
```

---

### Task 4: 每日研报锚点合入/拆分、最近交易日锚定与 `--report` 可选降级 (`core::report` + `cli.rs`)

**Files:**
- Modify: `src-tauri/src/core/report.rs`
- Modify: `src-tauri/src/cli.rs`（`run_report_mode` 支持可选追加投顾深度段，失败/超时优雅保留客观底账）

**Interfaces:**
- Consumes: `core::report::render`, `core::report::write_report_files`, `core::advisor_profile::load_advisor_config_at`
- Produces:
  - Constants & Types: `pub const REPORT_FACTS_ANCHOR: &str = "<!-- shisui-facts-anchor -->";`, `pub struct ReportMeta { pub engine_id: String, pub style_id: String, pub style_name: String, pub session_id: Option<String>, pub core_date: String, pub generated_at: String, pub degraded: bool, pub degraded_reason: Option<String>, pub based_on_latest_trading_day: bool }`
  - Functions:
    - `pub fn ensure_advisor_disclaimer(md: &str, style_id: &str) -> String`
    - `pub fn compose_advisor_daily_report(meta: &ReportMeta, ai_body: &str, facts_md: &str) -> String`
    - `pub fn split_report_sections(content: &str) -> (Option<ReportMeta>, Option<String>, String)`
    - `pub fn resolve_manual_report_date(snap_core_date: &str, requested_id: Option<&str>) -> Result<(String, bool), String>`
    - `pub fn generate_facts_markdown_for_snapshot(target_date: &str, snap: &MarketSnapshot, data_dir: &Path) -> Result<String, String>`

- [ ] **Step 1: Write failing Rust tests in `src-tauri/src/core/report.rs`**

覆盖 Review Focus #5 与向后兼容：
1. `compose_and_split_report_preserves_facts_anchor_across_style_reruns`：合入风格 A 后再换风格 B 重跑同一日期，`split_report_sections` 返回的新 meta 为风格 B，但锚点之后的 `facts_md` 与原始客观底账逐字节一致。
2. `legacy_report_without_anchor_splits_cleanly_as_facts_only`：旧版纯规则 Markdown 返回 `(None, None, original_content)`。
3. `ensure_advisor_disclaimer_appends_required_notice_when_missing`：若模型输出漏写「不代表李大霄本人观点」或「不构成投资建议」，函数自动补齐标准声明块。
4. `resolve_manual_report_date_anchors_to_latest_core_on_weekend_or_intraday`：周末/盘中时自动锚定 `snap.core_date` 并返回 `based_on_latest_trading_day = true`；空 `core_date` 返回明确错误。

- [ ] **Step 2: Run targeted tests to verify failure**

Run: `cd src-tauri && cargo test --offline --locked core::report::tests`
Expected: FAIL

- [ ] **Step 3: Implement anchor composition, disclaimer enforcement, and `--report` graceful hook**

- 在 `report.rs` 实现上述纯函数与快照渲染入口，保持既有 `generate_daily_report(target_date)` 与 `ensure_target_matches_core` 的严格交易日契约 100% 不变；
- 在 `cli.rs` 的 `run_report_mode()` 中：先完成原有纯客观底账落盘，再检查 `advisor_config.scheduled_task_use_advisor`（默认 `false`），为 `true` 时调用 Task 5 的引擎入口（总超时 180s），任何失败只写入 `note` 降级备注且进程仍 exit 0（不破坏当日底账）。*注：为保持每 Task 独立可编译，Task 4 先留好 trait/回调钩子，Task 5 接通实际 runtime 调用。*

- [ ] **Step 4: Run tests and clippy**

Run: `cd src-tauri && cargo test --offline --locked core::report && cargo clippy --offline --locked --all-targets -- -D warnings`
Expected: PASS

- [ ] **Step 5: Commit**

```bash
git add src-tauri/src/core/report.rs src-tauri/src/cli.rs
git commit -m "feat(report): add facts anchor composition, disclaimer guard and weekend date anchoring"
```

---

### Task 5: CC Switch 式多 CLI 引擎管理器、校验安装与 Job Object 托管 (`core::advisor_runtime`)

**Files:**
- Modify: `src-tauri/Cargo.toml`（显式声明 `zip = { version = "9.5.1", default-features = false, features = ["deflate"] }`，复用 `Cargo.lock` 既有缓存版本）
- Create: `src-tauri/src/core/advisor_runtime.rs`
- Modify: `src-tauri/src/core/mod.rs`（导出 `pub mod advisor_runtime;`）
- Modify: `src-tauri/src/cli.rs`（接入 `--report` 可选深度研报钩子）

**Interfaces:**
- Consumes: `core::advisor_profile::{AdvisorConfig, EngineUserPref}`, `core::advisor_context::write_session_context_atomic`, `core::ai_providers::resolve_request`, `core::ai_endpoint::validate_ai_target`
- Produces:
  - Types: `AdvisorEngineId`, `EngineInstallState`, `EngineStatusView`, `EngineUpdateInfo`, `AdvisorStreamEvent` (`Stage` / `Delta` / `ToolUse` / `Done` / `Error`), `AdvisorRunRequest`, `AdvisorRunResult`, `JobObjectGuard`
  - Functions:
    - `probe_all_engines(data_dir: &Path, cfg: &AdvisorConfig) -> Vec<EngineStatusView>`
    - `check_engine_release(engine_id: &str) -> Result<EngineUpdateInfo, String>`
    - `install_engine_online(data_dir: &Path, engine_id: &str, emit: impl Fn(AdvisorStreamEvent)) -> Result<EngineStatusView, String>`
    - `import_engine_local(data_dir: &Path, engine_id: &str, source_path: &Path, user_confirmed: bool) -> Result<EngineStatusView, String>`
    - `uninstall_managed_engine(data_dir: &Path, engine_id: &str) -> Result<(), String>`
    - `stop_managed_server(engine_id: &str)` / `restart_managed_server(...)`
    - `run_advisor_turn(data_dir: &Path, cfg: &AdvisorConfig, req: AdvisorRunRequest, cancel: Arc<AtomicBool>, emit: impl Fn(AdvisorStreamEvent) + Send + Sync) -> Result<AdvisorRunResult, String>`
    - `build_opencode_sandbox_config(plugin_dir: &Path, allow_web_search: bool) -> serde_json::Value`

- [ ] **Step 1: Write failing Rust tests in `src-tauri/src/core/advisor_runtime.rs`**

覆盖 Review Focus #2, #3, #4 与核心安全契约：
1. `opencode_sandbox_config_hard_denies_bash_edit_write_and_mounts_plugin`：生成的隔离配置中 `permission.bash == "deny"`, `permission.edit == "deny"`, `permission.write == "deny"`，并显式挂载 `shisui-advisor` 插件路径；`allow_web_search == false` 时同时禁用 `websearch`/`webfetch`。
2. `checksum_mismatch_and_zip_slip_reject_without_clobbering_existing_binary`：预先写入一个受管占位可执行文件，再用错误 SHA-256 与含 `../escape.exe` 条目的合成 zip 调用安装函数，断言返回错误且原受管文件字节哈希未被破坏。
3. `secondary_cli_requires_explicit_risk_acceptance`：`omp` 与 `custom_cli` 在 `external_cli_risk_accepted == false` 时，`run_advisor_turn` 直接返回 `ADVISOR_RISK_CONFIRM_REQUIRED` 错误且绝不启动子进程。
4. `job_object_and_cancel_terminate_stub_child_process`：使用隔离临时目录内的假 CLI stub 进程（纯原生可执行或 `cmd` 之外的安全测试子进程/Rust test helper），验证：① 正常流式返回文本与会话结果；② 触发 `cancel` 后子进程迅速终止退出码受控；③ `JobObjectGuard` drop 后常驻子进程立即被 OS 清理（`try_wait` 确认已结束）。
5. `error_messages_redact_api_key_and_tokens`：模拟传入含测试 API Key 的错误响应，断言返回给上层的错误文本绝不包含 Key 原文。

- [ ] **Step 2: Run targeted tests to verify failure**

Run: `cd src-tauri && cargo test --offline --locked advisor_runtime`
Expected: FAIL

- [ ] **Step 3: Implement `src-tauri/src/core/advisor_runtime.rs`**

- **Win32 Job Object 封装**：仅 `#[cfg(windows)]` 使用 3 个原生 `kernel32` FFI（`CreateJobObjectW`、`SetInformationJobObject` 设 `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`、`AssignProcessToJobObject`）+ RAII `CloseHandle`；所有子进程使用 `CommandExt::creation_flags(CREATE_NO_WINDOW)`，绝不调用 PowerShell 或 `cmd`。
- **在线下载与校验**：纯 Rust `ureq` 拉取 GitHub Releases API（支持 `opencode` -> `anomalyco/opencode`、`omp` -> `can1357/oh-my-pi`），从官方 checksums 资产匹配目标 Windows x64 包的 SHA-256，校验后使用 `zip` 安全解压（逐条目校验无 `..`/绝对路径），执行 `<staged_exe> --version` 验证通过后再原子替换 `<data_dir>/runtimes/<engine>/`。
- **OpenCode 常驻适配器**：
  - 优先懒启动 `opencode serve --hostname 127.0.0.1 --port <ephemeral>`（绑定 Job Object，设置 `OPENCODE_CONFIG_CONTENT` 锁定只读沙箱 + 同步 `plugins/shisui-advisor/plugin.js` 到隔离工作区 `.opencode/plugins/`；凭据模式为同步拾穗档案时仅通过子进程环境变量注入 API Key/Base URL/Model，不写明文 Key 到磁盘日志）；
  - 健康探测 `GET /global/health`（或端口就绪）后通过 `POST /session` + `POST /session/:id/message` + `GET /global/event` SSE 读取流式事件；若本地安装的 OpenCode 版本不支持 `serve` 端点，自动回退 `opencode run --format json --session <id>`。
- **OMP / `custom_cli` / `builtin_api` 适配器**：
  - `omp`：`omp --print --mode json`（cwd 锁定在隔离会话目录，读取 `context.json`）；
  - `custom_cli`：内置 DSH 预设模板（`--profile headless`）与自定义参数占位符 `{context_file}` / `{prompt_file}`；
  - `builtin_api`：复用 `crate::ai_request`（单步直接生成并触发 `Stage` / `Done` 事件）。

- [ ] **Step 4: Run tests, clippy, and license/PowerShell guards**

Run: `cd src-tauri && cargo test --offline --locked advisor_runtime && cargo clippy --offline --locked --all-targets -- -D warnings && cd .. && powershell -NoProfile -NonInteractive -ExecutionPolicy Bypass -File scripts/check_no_hidden_powershell.ps1 && powershell -NoProfile -NonInteractive -ExecutionPolicy Bypass -File scripts/check_licenses.ps1`
Expected: PASS（`NO_HIDDEN_POWERSHELL_OK` + `LICENSE_COMPLETENESS_OK`）

- [ ] **Step 5: Commit**

```bash
git add src-tauri/Cargo.toml src-tauri/Cargo.lock src-tauri/src/core/advisor_runtime.rs src-tauri/src/core/mod.rs src-tauri/src/cli.rs
git commit -m "feat(advisor): add CC-Switch style CLI manager, checksum installer, Job Object host and runtime adapters"
```

---

### Task 6: 会话编排、Tauri/Serve 命令注册与 `/api/advisor-stream` SSE (`advisor_session.rs`, `commands.rs`, `main.rs`, `serve.rs`)

**Files:**
- Create: `src-tauri/src/core/advisor_session.rs`
- Modify: `src-tauri/src/commands.rs`
- Modify: `src-tauri/src/main.rs`（注册全部新 Tauri 命令、桌面专有文件选择命令 `pick_advisor_engine_file` + `AUTHORIZED_PICKED_PATHS` 校验、Tauri 事件转发）
- Modify: `src-tauri/src/serve.rs`（新增受 token/Host/Origin/同用户校验的 `GET /api/advisor-stream` SSE 路由；将 4 个桌面专有安装/卸载/选文件命令列入拒绝分支）
- Modify: `src/web-adapter.js` 与 `src/web-fixtures.js`（补齐 demo 演示数据处理器与桌面专有 `UNSUPPORTED` 声明）

**Interfaces:**
- Consumes: `core::advisor_profile`, `core::advisor_context`, `core::advisor_runtime`, `core::report`
- Produces:
  - 全双端命令（桌面 + `--serve-web`）：`get_advisor_config`, `save_advisor_config`, `list_advisor_styles`, `save_advisor_style`, `delete_advisor_style`, `list_advisor_engines`, `check_advisor_engine_update`, `stop_advisor_engine`, `restart_advisor_engine`, `generate_advisor_daily_report`, `list_advisor_sessions`, `get_advisor_session_messages`, `send_advisor_message`, `cancel_advisor_run`, `delete_advisor_session`
  - 桌面端专有命令（`serve.rs` 显式拒绝）：`install_advisor_engine`, `import_advisor_engine_local`, `uninstall_advisor_engine`, `pick_advisor_engine_file`
  - 流式通道：Tauri `advisor-stream` Event + `--serve-web` `GET /api/advisor-stream`（`x-shisui-token` 鉴权）

- [ ] **Step 1: Write failing Rust & Node tests**

1. 在 `src-tauri/src/core/advisor_session.rs` 编写单测：
   - `same_date_report_generation_rejects_concurrent_overlap`（Review Focus #5：同日期并发锁拦截第二个请求返回 `ADVISOR_REPORT_BUSY`）；
   - `send_advisor_message_persists_user_and_assistant_turns_and_supports_cancel`。
2. 在 `src-tauri/src/serve.rs` 编写单测：
   - `advisor_stream_requires_valid_token_and_origin`（无/错 token 401，非法 Origin 403，合法 token 返回 200 `text/event-stream`）；
   - `serve_blocks_desktop_only_advisor_install_commands`（`install_advisor_engine` / `import_advisor_engine_local` / `uninstall_advisor_engine` / `pick_advisor_engine_file` 在 `/api/invoke` 返回不支持错误）。

- [ ] **Step 2: Run targeted tests to verify failure**

Run: `cd src-tauri && cargo test --offline --locked advisor_session serve::tests`
Expected: FAIL

- [ ] **Step 3: Implement `advisor_session.rs`, wire `commands.rs` / `main.rs` / `serve.rs`, and update `web-adapter.js` / `web-fixtures.js`**

- `advisor_session.rs` 维护进程级 `tokio::sync::broadcast::Sender<AdvisorStreamEvent>`、活动运行 `run_id -> Arc<AtomicBool>` 取消表与 `active_report_dates: Mutex<HashSet<String>>` 同日互斥守卫；
- `pick_advisor_engine_file` 通过 `tauri_plugin_dialog` 选择 `.zip`/`.exe` 并把路径记入既有 `AUTHORIZED_PICKED_PATHS`，`import_advisor_engine_local` 与 `save_advisor_config`（自定义路径）校验路径已授权；
- 在 `web-adapter.js` 中为全部只读/会话/研报命令提供逼真演示夹具（含李大霄风示例研报与盲区提示），将 4 个安装/选文件命令写入 `UNSUPPORTED`。

- [ ] **Step 4: Run Rust tests + `contract-sync.test.js` + `bridge.test.js`**

Run: `cd src-tauri && cargo test --offline --locked advisor_session serve::tests && cd .. && node --test tests/contract-sync.test.js tests/bridge.test.js`
Expected: PASS

- [ ] **Step 5: Commit**

```bash
git add src-tauri/src/core/advisor_session.rs src-tauri/src/core/mod.rs src-tauri/src/commands.rs src-tauri/src/main.rs src-tauri/src/serve.rs src/web-adapter.js src/web-fixtures.js
git commit -m "feat(advisor): wire advisor session orchestrator, IPC commands and /api/advisor-stream SSE"
```

---

### Task 7: 前端纯模型、每日研判双核工作台与设置页「投顾引擎与画像」(`src/advisor-model.js` + UI)

**Files:**
- Create: `src/advisor-model.js`
- Create: `tests/advisor-model.test.js`
- Modify: `src/layout-model.js`（在 `services` 分组新增 `{ key: "advisor", label: "投顾引擎与画像", desc: "CLI 引擎、投资者画像、风格" }`）
- Modify: `tests/layout-model.test.js`（同步导航项顺序断言）
- Modify: `tests/contract-sync.test.js`（将 `"advisor-model.js"` 加入 `SCRIPT_ORDER`）
- Modify: `src/index.html`（在 `layout-model.js` 前加载 `advisor-model.js`）
- Modify: `src/app.js`（每日研判双核工作台、流式事件监听、设置页「投顾引擎与画像」渲染与表单保护）
- Modify: `src/layout.css`（双栏工作台 `.report-advisor-layout`、追问聊天区、流式进度条、CC Switch 式引擎卡片与窄屏回流）
- Modify: `scripts/test.ps1`（将 `src/advisor-model.js` 加入 `node --check`，将 `tests/advisor-model.test.js` 加入 `$nodeTestFiles`）

**Interfaces:**
- Consumes: Task 6 全部命令与流式通道（Tauri `listen("advisor-stream")` / `--serve-web` `fetch("/api/advisor-stream")` 带 `x-shisui-token` 头）
- Produces:
  - `window.AM`（`src/advisor-model.js`）：`splitDailyReportAnchor(content)`, `reduceStreamState(prev, event)`, `engineBadgeModel(engine)`, `quickAskPrompts(profile, reportDate)`, `buildAdvisorMessageHtml(msg, esc, renderMd)`

- [ ] **Step 1: Write failing Node tests in `tests/advisor-model.test.js`**

覆盖核心前端逻辑与 XSS 边界：
1. `splitDailyReportAnchor` 正确拆分含 `<!-- shisui-report-meta: ... -->` 与 `<!-- shisui-facts-anchor -->` 的深度研报，以及无锚点的旧版纯底账报告；
2. `reduceStreamState` 正确归约 `Stage` → `Delta` 增量拼接 → `Done` / `Error`，且忽略过期 `run_id` 的迟到事件；
3. `buildAdvisorMessageHtml` 对恶意 `<script>` / `onerror=` 载荷做严格转义，输出中绝不含未转义脚本标签；
4. `engineBadgeModel` 区分桌面端与 `--serve-web` 网页版（网页版标记安装/导入按钮为桌面专有不可点）。

- [ ] **Step 2: Run Node tests to verify failure**

Run: `node --test tests/advisor-model.test.js tests/layout-model.test.js`
Expected: FAIL

- [ ] **Step 3: Implement `src/advisor-model.js`, Daily Report dual-pane workbench, and Settings「投顾引擎与画像」**

- **每日研判双核工作台（`renderReportPage` / `wireReportPanel`）**：
  - 顶部控制条：当前引擎状态徽标、风格下拉选择、「生成深度研报」与「取消」按钮（`aria-disabled` 忙态保焦）；
  - 视图切换：「深度研报 / 纯底账 / 原始 Markdown」（基于 `splitDailyReportAnchor` 切换，保留既有目录跳转与导出文件按钮）；
  - 宽屏（≥1280px）左右 62% / 38% 分栏，右侧「私人投顾追问」支持快捷追问芯片、多轮流式对话、无研报时即时开聊与「新建会话」；窄屏（<1280px）切换为顶部双页签；
  - 严格分离 `data-render-readonly`（消息流/阅读器）与 `data-render-form`（追问输入框），避免流式重绘抢走输入焦点。
- **设置页「投顾引擎与画像」**：
  - CC Switch 式多引擎卡片列表（OpenCode 默认推荐、OMP、自定义 CLI 含 DSH 预设、内置 API 兜底），展示状态/版本/路径、一键安装进度条、检查更新、本地包导入、重启/卸载、设为默认、凭据来源与联网开关（在 `--serve-web` 中安装/导入/卸载/选路径按钮明确标注「桌面版操作」）；
  - 投资者画像编辑卡（经验层级、风险偏好、周期、个人补充、隐私脱敏开关、定时任务开关）+ 顾问风格库（预览/新建/编辑/删除自定义风格 Markdown）。

- [ ] **Step 4: Run all Node syntax checks and unit tests**

Run: `node --check src/advisor-model.js && node --check src/app.js && node --test tests/*.test.js`
Expected: PASS（全部套件通过）

- [ ] **Step 5: Commit**

```bash
git add src/advisor-model.js src/layout-model.js src/index.html src/app.js src/layout.css tests/advisor-model.test.js tests/layout-model.test.js tests/contract-sync.test.js scripts/test.ps1
git commit -m "feat(ui): add Daily Report dual-pane advisor workbench and Settings CLI engine manager"
```

---

### Task 8: 冒烟覆盖、文档同步与全量隔离回归核验

**Files:**
- Modify: `scripts/smoke_release.ps1`（新增 `/api/advisor-stream` 401 鉴权校验 + `/api/invoke` 拒绝桌面专有 `install_advisor_engine` 断言）
- Modify: `DESIGN.md`, `UX-CONTRACT.md`, `README.md`（同步每日研判双核工作台、设置页「投顾引擎与画像」及多 CLI 引擎边界说明）

**Interfaces:**
- Consumes: Task 1–7 全部产物
- Produces: 通过完整隔离门禁与真机无头 Edge 视觉回归的可发布 M1 分支。

- [ ] **Step 1: Add smoke assertions in `scripts/smoke_release.ps1`**

在现有 serve 冒烟段落补充两条断言并打印标记：
- `GET /api/advisor-stream` 无有效 token 返回 401 → `SERVE_ADVISOR_STREAM_401_OK`；
- `POST /api/invoke` 调用 `install_advisor_engine` 返回 `ok: false` 且包含不支持提示 → `SERVE_ADVISOR_INSTALL_REJECTED_OK`。

- [ ] **Step 2: Sync `DESIGN.md`, `UX-CONTRACT.md`, and `README.md`**

更新每日研判读取顺序（双核工作台与锚点切换）、设置页「服务与数据」第 3 项「投顾引擎与画像」以及 OpenCode/OMP/自定义 CLI 一键安装与只读沙箱说明。

- [ ] **Step 3: Run full isolated gate and real headless Edge visual check**

Run (isolated `$env:APPDATA`):
1. `powershell -NoProfile -NonInteractive -ExecutionPolicy Bypass -File scripts/test.ps1 -Smoke`
2. `node scripts/test_serve_web_edge.js "src-tauri\target\debug\shisui.exe"`
3. 无头 Edge 实拍 `1280×820` 与 `980×640`（深/浅双主题）下的「每日研判双核工作台」与「设置 → 投顾引擎与画像」，确认无横向滚动溢出、字体层级清晰、焦点与表单边界完好。
Expected: `TEST_OK`、`SERVE_WEB_EDGE_TEST_OK`、视觉实拍无缺陷。

- [ ] **Step 4: Commit**

```bash
git add scripts/smoke_release.ps1 DESIGN.md UX-CONTRACT.md README.md
git commit -m "docs(advisor): sync docs and add advisor runtime smoke guards"
```
