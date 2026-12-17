# 上证50 最小研究卡（1.6.x 独立批次）实现与验收记录（2026-12-17）

- 依据：[小规格](<../../../superpowers/specs/2026-12-16-sse50-research-card-minimal-design.md>)（位于 `docs/superpowers/specs/`）与用户 2026-12-17 确认口径。
- 范围：只读个股研究卡，先覆盖 000016 当前 50 只静态名单；无网络默认路径，不接付费/外部数据源，不评分，不出交易方向/目标/仓位类内容。
- 版本保持 **1.5.2**；不改安装器、发布产物、更新源与版本号；所有实现提交仅本地，未 push、未发布。已安装 `E:\Shisui\Shisui.exe`（1.5.2）未被替换。
- 本地提交基线：`eff7716`（本轮开始前已 push）；实现提交 `70a88ff` → `a1cf669` → `9390db8` → `457b9e8`；本验收/文档提交为第 6 步（§5 的 6 个提交顺序中，第 1 步规格/决策已于 `59dbd71` 合入，故本轮新增 5 个提交）。

## 1. 名单与行业模板（WP1，`70a88ff`）

### 1.1 官方来源与获取记录

- 官方文件 URL：`https://oss-ch.csindex.com.cn/static/html/csindex/public/uploads/file/autofile/cons/000016cons.xls`（中证指数官网自动文件 `000016cons.xls`）。
- 下载时间：**2026-12-17 11:15:25 +08:00**（HTTP `Date: Thu, 17 Dec 2026 03:15:21 GMT`）。
- HTTP 响应：`200 OK`，`Content-Type: application/vnd.ms-excel`，`Content-Length: 14336`，`Last-Modified: Wed, 16 Dec 2026 14:35:52 GMT`（北京时间 2026-12-16 22:35:52）。
- 源文件 SHA-256：`043815df562e8f5b2ee6b1db07fe042767bc2503ec51eeba94f187ae7707ae80`。
- 工作簿 Date 列全部为 `20261216`，指数代码 `000016`；数据行 **50**，代码唯一数 **50**，名称唯一数 **50**；首行 `600028 中国石化`。仅取代码/名称生成静态截图，未把第三方推断或权重当官方字段。
- 随仓库静态 CSV：`docs/reference/sse50-constituents-2026-12-16.csv`，字段 `code,name,as_of,industry_template,source_note`；所有行 `as_of=2026-12-16`，`source_note=中证指数官网 000016cons.xls 20261216 快照`。
- CSV SHA-256：`a5a892f9cc054fd6de93c2c9b73683c604a367b40f174c21f070292dadbc70a3`。
- 取舍：名单文件编译期 `include_str!` 嵌入二进制；运行时不联网、不写名单，更新只走人工修改文档 CSV 的提交。

### 1.2 模板版本 `sse50-card/v1` 与人工映射

- 五个模板：银行、保险、券商、周期、消费；定义含 `code/label/rule_version/filter/financial_exemption`。`待归类` 不是第六个模板，而是不确定时的显式缺口。
- 50 只模板计数：银行 **6**、保险 **3**、券商 **3**、周期 **14**、消费 **4**、待归类 **20**。映射按主营业务人工标注（与规格内示例一致：周期含石化/煤炭/有色/化工/建材等，消费含食品饮料/零售/汽车等）；**20 只归待归类，不猜测**；模板仅是展示与证据筛选器，不产生分数。
- 整份校验（Rust 纯函数）：恰好 50 行；代码 6 位数字且唯一；名称非空且唯一；`as_of` 合法；模板必须是五类之一或 `待归类`；`source_note` 非空；表头必须精确 5 列。任一错误（重复代码/名称、49/51 行、坏字段/坏表头等）整份拒绝。
- 测试（先失败后通过）：`static_sse50_list_has_exactly_50_unique_official_snapshot_rows`、`constituent_csv_rejects_duplicate_code_or_name_and_missing_or_extra_rows`、`constituent_csv_rejects_invalid_field_values_and_bad_header`。

## 2. 手工财报 CSV 与 schema v3（WP2，`a1cf669`）

- 专用入口 `preview_sse50_financials_csv`（dry-run 只读）与 `import_sse50_financials_csv`（确认写库）；**不改变现有** `parse_financial_csv` / `save_financial_report` / `upsert_stock_financials` 行为。
- 表头冻结为 15 列：`stock_code,period_end,disclosed_at,report_type,currency,unit,revenue,net_profit,operating_cash_flow,capex,equity,total_liabilities,total_shares,dividend_per_share,roe`。
- 校验与原因码（逐行返回 `row/stock_code/field/reason/message`）：证券须在上证50静态名单（`SSE50_IMPORT_STOCK_NOT_IN_UNIVERSE`/`SSE50_IMPORT_INVALID_STOCK_CODE`）；日期合法；`disclosed_at >= period_end`（`SSE50_IMPORT_DISCLOSED_BEFORE_PERIOD_END`）；`report_type` 仅 `annual/semi/q1/q3/interim` 且与 `period_end` 类型匹配；`currency=CNY`；`unit` 仅 `元/万元/亿元`；数字须有限（`SSE50_IMPORT_INVALID_NUMBER`）；`total_shares` 若填写须 >0；同批 (code,period_end,disclosed_at) 重复拒绝；列数/表头错误给出明确原因码。
- 口径：`revenue/net_profit/operating_cash_flow/capex/equity/total_liabilities` 六个金额字段按 `unit` 复用 `research::normalize_financial` 归一到「元」；`total_shares`、`dividend_per_share`、`roe` 为数量/比率，不随金额单位缩放（测试断言 10000 股仍为 10000、每股股利 0.5 仍为 0.5）。数值留空保存 NULL，由卡片显示缺口；不写 0 代替。
- **dry-run**：不写库；返回总行/有效/错误行、全部逐行错误、有效行预览和差异动作：`insert`（新报告期）、`new_version`（同报告期新披露日）、`update_same_version`（同一披露日重复导入，更新该版本行）。
- **确认导入**：若存在任意行错误整批拒绝（`SSE50_IMPORT_HAS_ERRORS`），不部分写入；有效批次复用 `ShisuiDb::upsert_stock_financials` 同一事务写 `stock_financials`（当前快照）与 `stock_financials_versions`（schema v3 版本历史，主键 code+period+disclosed_at）。
- **PIT/版本验收**：同报告期先披露 2025-03-20 净利 20 万元、后修订 2025-08-15 净利 22 万元；cutoff 2025-06-01 只读见原值（归一后 200000 元），cutoff 2025-12-31 只读见修订值（220000 元），版本表保留两个披露日。v3 起点前 cutoff 显式 `PIT_PARTIAL_RESTATEMENTS_BEFORE_V3`。
- **事务回滚验收**：测试用真实 SQLite `BEFORE INSERT` 触发器在第二批第二只证券注入 ABORT；第一只已经写入的 latest/version 行一并回滚为零，错误 `SSE50_IMPORT_TRANSACTION_FAILED`。
- 先失败后通过 4 个测试：`manual_sse50_csv_preview_validates_rows_and_actions_without_writing`、`manual_sse50_csv_import_preserves_versions_and_point_in_time_knowledge`、`manual_sse50_csv_reports_row_errors_and_rejects_entire_batch_without_partial_write`、`manual_sse50_csv_rolls_back_transaction_on_mid_batch_database_failure`。

## 3. 四类研究卡与只读证据（WP3/WP4，`9390db8`）

- 纯只读 `build_sse50_evidence(db, code?, as_of, knowledge_cutoff?, local_facts)`；默认选中静态名单第一只 `600028`；非法代码返回 `SSE50_STOCK_NOT_IN_UNIVERSE`；`as_of`/cutoff 非法或 cutoff>as_of 拒绝。所有财报查询走现有 `ShisuiDb::query_stock_financial_versions_at(code, cutoff)`，只取 cutoff 前每期最新版本。
- **质量卡**：复用 `research::compute_multi_period_quality`，只取 3–5 个年报（`period_end` 12-31）；不足 3 年显示「需要更多证据」+ `QUALITY_ANNUAL_REPORTS_UNDER_3`（已知 0/1/2 年仍如实显示期数）。事实：可用年报期数、ROE 中位数、3–5 年累计经营盈余/净利润、最近年报资产负债率、年度分红记录。`sse50-card/v1` 筛选线：ROE 中位数 ≥10%；至少 3 个年度有分红记录；非金融模板累计经营盈余/净利 ≥0.8 且资产负债率 ≤70%。银行/保险/券商为金融模板：经营现金流/净利、资本开支类阈值豁免（显示「不适用」+ `FINANCIAL_TEMPLATE_EXEMPT`），但 ROE/分红/杠杆事实仍陈列并参与证据充分性判断。
- **估值卡**：只用本地可选事实文件 `<data_dir>/sse50/valuation-facts.json`（只读；数组字段 `stock_code,as_of,pe,pb,dividend_yield,source`；缺失文件返回空，不创建文件，不联网）。选择 `as_of <= knowledge_cutoff` 的最新记录；超过评估日 30 天标过期（`VALUATION_FACT_STALE`），晚于 cutoff 不可见（`VALUATION_FACT_AFTER_CUTOFF`），无记录 `VALUATION_FACTS_MISSING`，缺字段 `VALUATION_PE_MISSING`/`VALUATION_PB_MISSING`/`VALUATION_DIVIDEND_YIELD_MISSING`，缺来源 `VALUATION_SOURCE_MISSING`；所有缺失值显示「暂无」+原因，事实可用时展示数值/as_of/source。参考区间（仅模板筛选，不保证回报）：银行 PE 4–10 / PB 0.4–1.2 / 股息率 ≥3%；保险 5–15 / 0.6–2.0 / ≥2%；券商 8–25 / 0.8–2.5 / ≥1%；周期 5–20 / 0.5–2.5 / ≥1%；消费 10–35 / 1.5–8.0 / ≥1%。越界记 `VALUATION_OUTSIDE_TEMPLATE_REFERENCE` 且结论为需要更多证据。
- **风险卡**：按模板给特定清单与事实，不做风险打分。银行缺不良率/拨备 → `RISK_ASSET_QUALITY_INPUTS_MISSING`；保险缺偿付/利差久期 → `RISK_SOLVENCY_INPUTS_MISSING`/`RISK_SPREAD_INPUTS_MISSING`；消费缺需求/库存 → `RISK_DEMAND_INVENTORY_INPUTS_MISSING`；周期/消费看 3–5 年累计经营现金流/净利；所有已归类模板展示年报净利区间与杠杆事实（金融模板杠杆仅陈列不设统一阈值）；缺失列原因码，不猜测。
- **缺口卡**：聚合模板待归类、无可见财报、v3 部分覆盖、质量/估值/风险卡缺口并去重；无缺口且模板已归类时才为「值得研究」，否则「需要更多证据」；模板未归类时四卡统一「不在能力圈」+ `TEMPLATE_UNCLASSIFIED`，风险卡 `template_scope` 明确 missing。
- 输出 JSON 经 `serde_json` 全量扫描，断言不包含：`买入`、`卖出`、`加仓`、`减仓`、`目标价`、`仓位`、`评分`（测试 `sse50_evidence_is_neutral_readonly_and_selects_first_constituent_by_default`）。同时含缺口/金融豁免/估值可见性/中性测试共 4 个（先失败后通过）。

## 4. UI 与命令边界（WP5，`457b9e8`）

- UI：研判页 `RESEARCH_VIEWS` 增加 `["sse50", "上证50研究"]`，与「沪深300研究」并列；**不新增顶级导航**。只读槽位 `#sse50-research-readonly[data-render-readonly]` 显示静态名单按钮（`data-sse50-code`）与选中证券四张卡；缺失值显示「暂无」+原因码；名单不可用时明确缺失。
- 手工 CSV 表单 `#sse50-import-form[data-render-form]` 与只读槽位分离：文件选择（本地 `file.text()`，上限 2 MiB）、「预览校验」dry-run、确认预检后「确认导入」、预览结果 `#sse50-preview-result` 位于表单区，展示逐行错误与版本差异动作。不会把 dry-run 当写库；不会自动重试导入；成功后刷新只读证据。
- T3：`refreshResearchReadOnly` 对 `researchMode === "sse50"` 直接返回，不重绘页签、不触碰 CSV 表单或只读槽位；只读刷新仅由 `loadSse50Research` 显式调用 `updateSse50ReadOnly` → `writeReadOnlyHtml(el, sse50EvidenceHtml())` 写入受保护槽位。CSV 预览/导入结果只在显式用户动作中更新表单区，经过状态忙态保护。
- 命令与边界：

| 命令 | 实现 | Tauri | `--serve` | demo |
| --- | --- | --- | --- | --- |
| `get_sse50_research` | `core::sse50::get_sse50_research`；`commands::dispatch` + `wrapper!` + `main.rs` 注册 | 可用（只读） | 可用（只读本地 DB/可选本地估值文件） | `web-adapter` `demoSse50Evidence` 明确演示/缺失，不读本机 |
| `preview_sse50_financials_csv` | `core::sse50_cmd` 直接 `#[tauri::command]`；`main.rs` 注册 | 可用（dry-run 只读本机 DB） | `commands.rs` 显式 unsupported，返回 `--serve 模式暂不支持：preview_sse50_financials_csv` | `web-adapter UNSUPPORTED`；按钮标「仅桌面版」并禁用 |
| `import_sse50_financials_csv` | 同上，事务写本机 schema v3 | 可用 | 显式 unsupported | 显式 unsupported；按钮标「仅桌面版」并禁用 |

- `research-model.js` 的 `RESEARCH_DESKTOP_ONLY_COMMANDS` 加入预览/导入两命令；`researchActionPolicy` 对 serve/demo 返回 blocked+「仅桌面版」，Tauri 不 blocked；前端 `actionAttrs`/`researchButtonLabel`/`blockedByDesktopOnly` 与点击守卫双保险。`contract-sync`/`contract-allowlist.json` 无需新增例外（静态互检全部通过）。
- TDD：先加失败测试 `SSE50 CSV preview/import are host-write actions...`（research-model）与 `1.6.x SSE50 UI: ... T3 guard`（render-boundary），实现后通过；并保持既有 8 个 desktop-only 研报命令/浏览模式测试。

## 5. 验证与真实入口结果

### 5.1 自动化测试与门禁

- 本轮新增 Rust 单测 **11** 个（WP1 3、WP2 4、WP3/WP4 4）；每次先观察到失败/无法编译，再实现转绿。
- Node 新增 **2** 个测试（desktop-only policy、SSE50 T3 静态契约）；与之相关套件通过。
- 在实现完成后的最终工作树运行：`powershell -NoProfile -NonInteractive -ExecutionPolicy Bypass -File scripts/test.ps1 -Smoke -NodePath "C:\Users\31948\.dsh\dsh-runtimes\dsh-next-primary-runtime\dependencies\node\bin\node.exe"` → `GATE_EXIT=0`，`TEST_OK`、`SMOKE_OK`。
  - Rust：**550 passed / 0 failed / 1 ignored**；helper：**6 passed**；Node：**199 passed / 0 failed**（含新增 2 个）。
  - Clippy `--all-targets -- -D warnings`：通过；`VERSION_INFO_OK 1.5.2`；真实进程 smoke 全通过。日志：`target/sse50-gate-preaccept.log`（未跟踪）。
- 单独 `git diff --check` 无输出；结果见本步骤最终复跑记录/提交。

### 5.2 隔离 `--serve` 真实入口（debug，非安装 release）

- 由全量门禁构建的 `src-tauri/target/debug/shisui.exe` 以 `--serve --data-dir <target/sse50-accept/data> --web-dir src --port 0` 启动（隔离数据目录；测试结束主动停止该测试进程 PID，不影响已安装 Shisui PID 23616/真实 APPDATA）。
- `POST /api/invoke get_sse50_research {as_of:"2026-12-17",knowledge_cutoff:"2026-12-17"}` 返回 `ok=true`：`index=000016`、`rule=sse50-card/v1`、`constituents=50`、`templates=5`、默认 `selected=600028` 中国石化（周期，模板已知）；四卡均为「需要更多证据」；估值 PE 事实为 `暂无`/`VALUATION_FACTS_MISSING`/`missing`；财报 `status=missing, reports=0, annual=0, partial=false`。
- 同入口传 `code=600036` 返回 `selected=600036`（银行）；质量卡为「需要更多证据」；风险卡 `asset_quality` 缺失原因 `RISK_ASSET_QUALITY_INPUTS_MISSING`。
- 同入口调用 `preview_sse50_financials_csv` 与 `import_sse50_financials_csv`（带合法样例 CSV）均返回 `ok=false`，错误为 `--serve 模式暂不支持：preview_sse50_financials_csv` / `...import_sse50_financials_csv`，证明仅桌面边界；serve 数据目录只创建本机 DB，未成功导入。
- 在隔离 `<data-dir>/sse50/valuation-facts.json` 写入 600036 的 2026-12-16 本地事实（PE 6.5/PB 0.8/股息率 4.2/source=acceptance-local-json），重启同一 debug `--serve` 再查 600036：估值卡结论 **值得研究**、PE `6.50`、as_of `2026-12-16`、source 回显正确、股息率 `4.20%`。全程无网络请求，测试结束停止进程。
- 探针脚本保存在未跟踪 `target/sse50-serve-probe.ps1`、`target/sse50-serve-valuation-probe.ps1`（不提交）。

### 5.3 NOT_RUN（如实保留）

- **真实桌面 Tauri/WebView2 新页签的视觉/交互/焦点/键盘/读屏**：未启动包含本批代码的 Tauri GUI（已安装 1.5.2 release 为旧构建，未重建/替换）；因此无新页签截图、真实点击选股/预览/确认导入的桌面 UI 证据。
- **Tauri 桌面手工 CSV 选择→dry-run→确认导入落盘的真实 GUI 路径**：未运行（核心导入/回滚/PIT/版本已有 Rust 隔离 DB 测试；`--serve` 只验证了拒绝边界）。真实桌面 `get_sse50_research` wrapper 与 `preview/import` 的 Tauri 命令注册通过编译/契约测试，但未做安装态点击验收。
- **真实本地估值事实文件在桌面 UI 的显示**：仅通过隔离 `--serve` 实测读取；桌面 GUI 未截图。
- **真实数据源/联网**：无。未接 Tushare/Baostock/付费源；未新增自动抓取；不调用任何行情/估值网络接口。东财自动财报抓取未改动、未作为本批默认或必需路径；其“手工触发后核对再导入”的现存行为本批未重测。
- **全量 300 股/历史 PIT/其他指数/真机发布矩阵**：不属本批，执行保持 NOT_RUN；不变量/版本/发布未改。
- **模板人工归类复核**：50 只代码/名称来自官方快照，但 `industry_template` 是人工按业务归类，20 只为待归类；业务侧可在不改变 v1 版本的前提下通过人工提交修订模板映射（变更应走新规则版本或记录说明）。

## 6. 提交与文件索引

| 顺序 | 提交 | 内容 |
| ---: | --- | --- |
| 1 | `59dbd71`（本轮前已 push） | docs(spec): add minimal SSE50 research card design and workload（§5 第 1 步） |
| 2 | `70a88ff` | feat(research): add static SSE50 list and five industry templates |
| 3 | `a1cf669` | feat(research): import manual CSV financials into schema v3 |
| 4 | `9390db8` | feat(research): compute SSE50 quality risk valuation and gap cards |
| 5 | `457b9e8` | feat(ui): add readonly SSE50 research tab with desktop-only CSV actions |
| 6 | （本验收/文档提交） | test(acceptance): verify SSE50 minimal research card（门禁与隔离真实入口验证；纯本地提交） |

- 代码/数据：`docs/reference/sse50-constituents-2026-12-16.csv`、`src-tauri/src/core/sse50.rs`、`src-tauri/src/core/sse50_cmd.rs`、`src-tauri/src/core/mod.rs`、`src-tauri/src/core/db.rs`（新增版本披露查询 helper）、`src-tauri/src/commands.rs`、`src-tauri/src/main.rs`、`src/research-model.js`、`src/web-adapter.js`、`src/app.js`。
- 测试：`tests/research-model.test.js`、`tests/render-boundary.test.js`；Rust 单测同文件 `core::sse50::tests`（11）。
- 文档：本记录、`CHANGELOG.md [Unreleased]`、`docs/PLAN.md` §7.2/§13、`README.md` 开发中说明。
- 版本保持 1.5.2；未改安装器/发布产物；未 push；A-01 等账本状态等用户验收后再改。
