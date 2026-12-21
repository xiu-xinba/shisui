# 前序欠账本机数据正确性补测与浏览模式研报口径（2026-12-16）

- 基线：`origin/main` = `59dbd71`（用户拍板/规格/VM 清单文档已 push）。本记录中的功能与测试提交均为**本地提交，不 push、不发布、不改版本号**（版本保持 1.5.2）。
- 决策依据：用户 2026-12-16 拍板（账本决策快照；PLAN §3/§7.2/§8/§13）。
- 结论：本轮完成真实 `--serve` 进程边界补测、旧 Pack 无冲突标记的真实磁盘加载 fixture、浏览模式研报按钮口径小修；**其余指定的数据正确性项未全部完成，仍开放/NOT_RUN，不能宣称第 1 步全部收口**。

## 1. 已完成项

### 1.1 B-02 真实 `--serve`：连接上限与慢请求头超时（已覆盖）
- 改动：`scripts/smoke_release.ps1` 在既有真实进程冒烟（隔离 data-dir、同目录双实例拒绝、CSP/XFO、401/403、拒绝未受检 `save_holdings`、持仓 CAS）之后，新增原始 TCP 探针：
  - 同时打开 **72** 个空闲连接压到 64 连接上限，再发第 65+ 个 HTTP 请求；服务端必须直接关闭该连接且不返回响应字节（3 秒读取内 EOF，不能超时为通过）。
  - 发一个没有结束 CRLF 的挂起请求头；连接必须在约 10 秒（header_read_timeout）才由服务端关闭，不能提前关闭、不能收到响应、不能超时未关。
- 先写测试后运行：1.5.2 release exe 直接执行增强后的 `scripts/smoke_release.ps1`，输出：
  ```
  SERVE_DATA_DIR_IN_USE_OK
  SERVE_SECURITY_HEADERS_OK
  SERVE_UNAUTHORIZED_401_OK
  SERVE_FORBIDDEN_ORIGIN_403_OK
  SERVE_UNCHECKED_SAVE_REJECTED
  SERVE_HOLDINGS_CAS_OK
  SERVE_REAL_CONNECTION_CAP_OK
  SERVE_REAL_HEADER_TIMEOUT_OK elapsed=10.0s
  SMOKE_OK
  ```
- 结果：代码逻辑已存在，本轮确认已修/已实现，无需改生产代码；记录为可复核测试（`SERVE_REAL_CONNECTION_CAP_OK`、`SERVE_REAL_HEADER_TIMEOUT_OK`）。
- 本地提交：`6274992 test(serve): probe real-process connection cap and slow-header timeout`。

### 1.2 B-05 旧 Pack 无冲突检测标记：真实 manifest 文件加载与国债降级（已覆盖，fixture 限定）
- 改动：`src-tauri/src/core/data/mod.rs` 新增测试 `legacy_pack_without_conflict_marker_loads_and_bond_degrades`。流程不是仅改内存结构：先用既有构建器生成 Pack，随后从磁盘改写 `pack/packs/<id>/manifest.json`（删掉 Bond10 文件项的 `conflict_checked` 字段）并重写 `pack/current.json` 的 manifest SHA-256，再走真实 `pack::load_current(&data_dir)` 重新校验 deserialize/SHA/路径，最后调用 `pack_bond`。
- 断言：旧 manifest 仍能加载；Bond10 的 `conflict_checked` 解码为 `None`；`pack_bond(&loaded)` 返回 `None`（旧、未核验冲突的国债降级，不当作有效序列）。
- 运行：`cargo test --offline --locked legacy_pack_without_conflict_marker_loads_and_bond_degrades -- --nocapture` → `1 passed; 0 failed`。
- 限定：fixture 由新 Pack 构建后移除标记来模拟旧 schema 形态，**不是从历史发行包回收的真实旧文件**；覆盖的是旧 manifest 的真实磁盘 deserialize/hash 校验与运行时降级。
- 本地提交：`81fb0ec test(pack): load legacy markerless manifest and degrade unchecked bond`；另 `2239de6` 为同一提交的 clippy 修正（把嵌套 if 折叠），全量 clippy 通过。

### 1.3 B-30 浏览模式研报按钮口径（已覆盖：契约/静态测试；无真实浏览器截图）
- 口径：依赖本机文件/研报写盘的研报命令在 `serve`/`demo` 统一不可用，按钮 `aria-disabled="true"`、带 `data-desktop-only="true" title="仅桌面版"`、可见文案以「（仅桌面版）」结尾，点击处理器先提示「仅桌面版：该操作依赖本机文件或研报写盘，请在桌面版使用。」并返回；Tauri 保持原样全可用。
- 纳入命令（与 `commands.rs` serve unsupported 列表一致）：`build_research_snapshot`、`generate_research_report`、`save_research_bundle`、`export_research_bundle`、`export_evidence_pack`、`import_research_bundle`、`parse_financial_text`、`save_financial_report`。
- 实现：`src/research-model.js` 新增 `researchActionPolicy(runtime, cmd)` 与 `RESEARCH_DESKTOP_ONLY_COMMANDS`；`src/app.js` 的 8 个按钮使用统一属性/文案/守卫；`setBusyButton(false)` 保留 desktop-only 的禁用态，避免草稿事件重新启用。`fetch_stock_financials` 不在“本机文件/写盘”列表内（serve dispatch 支持在线拉取；demo 既有 unsupported 文案保留），不纳入本轮禁用。
- 测试：`node --test tests/research-model.test.js tests/render-boundary.test.js` → **51 passed**（含纯模型测试：serve/demo 全部 8 命令 blocked、标签「仅桌面版」，Tauri 全部不 blocked；静态契约断言每个按钮使用 `actionAttrs`/`researchButtonLabel`/`blockedByDesktopOnly`，且 `setBusyButton` 保留 data-desktop-only 禁用）。
- 限定：只有模型/静态契约测试；没有启动 serve/demo 浏览器做视觉或真实点击截图（Step2/后续可补）；未改版本。
- 本地提交：`4803ee1 fix(ui): mark desktop-only research actions in browse modes`。

## 2. 全量门禁

- 命令：`powershell -NoProfile -NonInteractive -ExecutionPolicy Bypass -File scripts\test.ps1 -Smoke`（结果 `TEST_OK`，`GATE_EXIT=0`）。
- 结果：版本一致性通过；cargo profile guards、无隐藏 PowerShell、安装器任务/更新/卸载/冲突/回滚/路径自检全部通过；`cargo clippy --offline --locked --all-targets -- -D warnings` 通过；Rust 测试 **536 passed / 0 failed / 1 ignored**（shisui-setup-helper 另有 6 passed）；Node 各套件全部通过（合计 **197 passed / 0 failed**）；debug 产物构建成功；真实进程 `smoke_release.ps1` 输出全部 `*_OK`、`SERVE_REAL_CONNECTION_CAP_OK`、`SERVE_REAL_HEADER_TIMEOUT_OK elapsed=10.0s`、`SMOKE_OK`、`TEST_OK`。
- 说明：`ignored` 是原有测试属性，本轮未新增忽略；没有改版本号、安装器、release 产物或发布。

## 3. 本轮尚未完成 / 仍开放（NOT_RUN，不得当成通过）

- **B-04** 盘前/盘中缓存按目标日校验的真实时间入口：现有单元测试已有（本轮全量测试通过），尚未构造可控时钟 + 隔离数据目录真实入口回放。
- **B-06 / B-07** ERP 时效/域校验、评估截止/历史未覆盖：现有 `erp_requires_a_recent_common_date`、`out_of_range_pe_and_dividend_are_rejected`、`assessment_uses_independent_eval_cutoff_and_blocks_incomplete_history` 等单测/夹具通过，但未做真实/存档数据入口验收；真实历史可得性仍缺可靠 PIT 发布时间。
- **B-29** 日历年度覆盖与生产 K 线交叉校验：尚未实现/未补测试，仍开放。
- **C-05** 供应商一侧真实故障/回退注入（受控代理或本地上游返回错误、超时、坏包、半包）：既有 `source_router_failover_and_circuit_breaker_and_sqlite_degradation` 单测/夹具通过不等同真实上游故障注入；尚未建立受控代理/上游入口测试，仍开放。
- **C-06** 构造短/长缓存末价 5/4 元并驱动真实桌面取数命令与 `--report` 双入口离线回放：现有 `shared_quote_drives_market_value_500`、`report_table_uses_shared_quote_and_never_tech_fallback` 等函数级测试通过，但尚未新增隔离 APPDATA/data-dir 的夹具回放脚本；仍开放/NOT_RUN。
- **B-17** 重复证券末行覆盖的测试语义仍需用户拍板；未擅自改。
- **Step2** 1.5.2 真实桌面壳 E2E（启动/托盘/单实例/窗口状态、原生选择器+导入落盘、真实 OCR、16:10 计划任务与报告、IME/剪贴板、更新弹层）：本轮未执行，全部 NOT_RUN。已探测 Computer Use 能力：Windows、sessionLocked=false、accessibility/screenRecording=true、systemInput=false（窗口级键盘）；未对真实用户数据启动应用或执行交互，避免污染。
- 隔离 VM 矩阵：仅交付 `docs/acceptance/shisui/vm-retest-matrix-2026-12-16/checklist.md`，没有执行；真实 `/S`、`/UPDATEVIEW`、跨版本原位升级、卸载、失败回滚/降级、v3 备份恢复、第二 Windows 用户、125%/150% DPI、非 UTC+8 全部仍 NOT_RUN。
- 真实联网全量 300 股广度与实时供应商故障：保持 NOT_RUN，另需授权网络窗口。
- `recover/qoder-floating-ui` 只读评审：尚未执行，仍开放（D-01）。

## 4. 复现命令与证据位置

```powershell
# 真实 serve 进程（release exe，约 15s）
powershell -NoProfile -NonInteractive -ExecutionPolicy Bypass -File scripts\smoke_release.ps1 -ExePath (Resolve-Path src-tauri\target\release\shisui.exe).Path
# 旧 Pack 磁盘 manifest fixture
cargo test --offline --locked legacy_pack_without_conflict_marker_loads_and_bond_degrades -- --nocapture   # cwd src-tauri
# 浏览模式研报按钮纯模型/静态契约
node --test tests\research-model.test.js tests\render-boundary.test.js
# 全量门禁
powershell -NoProfile -NonInteractive -ExecutionPolicy Bypass -File scripts\test.ps1 -Smoke
```

- 运行日志：`target/serve-real-smoke.log`、`target/step1-gate.log`（工作区未跟踪，不随提交）。
- 相关账本：`docs/acceptance/shisui/backlog-ledger-2026-12-16/report.md`（B-02/B-05/B-30 → 已覆盖；统计 92 行：已覆盖 32 / 仍开放 51 / 明确不做 9 / 无法确认 0）。
- 已 push 的文档：`c67acc5` 决策记录、`59dbd71` 上证50 规格与 VM 清单；GitHub Actions 最新成功 run `49831641417`（`59dbd71`）；较早 `c67acc5` 的 run `49831053742` 被后续 push 取消（cancelled，superseded）。
- 本地功能/测试提交（未 push）：`6274992`、`81fb0ec`、`2239de6`、`4803ee1`。

## 5. 补充轮（2026-12-17 00:25–01:05）：恢复的缓存回放、供应商故障注入、日历/ERP 校验与桌面 E2E 尝试

### 5.1 C-06 5/4 元短/长缓存双入口离线回放（已覆盖，限定）
- 生产代码轻量重构（无行为变化）：`report::generate_daily_report_from_snapshot` 拆为生产 `generate_daily_report` 仍先 `fetch_market(true)` 再调用 `generate_daily_report_with`；后者把 data-dir、持仓读取、共享报价、K 线取数作为参数注入，生产包装始终传真实 `store::data_dir()` / `data::holding_quotes` / `data::sina_kline`。数据层新增显式缓存目录变体：`cached_json_route_with_validated_in_dir`、`sina_kline_with_cache_dir`、`holding_quotes_with_cache_dir`；原 `sina_kline_with`/`holding_quotes` 仍使用真实 `cache_dir()`。
- 离线测试：`core::report::hs300_report_tests::offline_5_vs_4_quote_cache_replays_into_shared_report_owner`。隔离目录写入 `kline_sh510300_1_<今日>.json` 末价 **5**、`kline_sh510300_250_<今日>.json` 末价 **4**；调用真实缓存读取变体断言短缓存得 5、长缓存得 4；再走报告生产装配（持仓闭包、共享报价 5、250 日技术缓存 4、渲染、写盘）断言报告明细为 `5.000 | 3.000 | 100 | +66.7%` 且不出现 `4.000 ... +33.3%`；报告写入注入数据目录 `reports/`。定向测试 1 passed。
- 真实桌面取数命令：增强 `scripts/smoke_release.ps1`，在真实 `--serve --data-dir` 进程里写入同一 5/4 缓存对，调用真实 `/api/invoke` 的 `get_quote_snapshot`，断言短缓存返回 `price=5`、`date=2026-12-16`；实际输出 `SERVE_QUOTE_SHORT_CACHE_5_OK`、`SMOKE_OK`（debug 1.5.2 exe 与全量 gate 均通过）。
- **边界**：`--report` 的外部进程与网络 `fetch_market(true)` 阶段**未在离线夹具中实际启动**（避免真实联网/真实 APPDATA）；离线回放以固定 `MarketSnapshot` 替代网络前置，验证其后的真实报告生产装配、真实 250 日缓存与真实共享报价归属。原 `42e4eea` 曾用进程级 `DATA_DIR_OVERRIDE` 导致并行测试互相影响，已由 `602b983` 改为显式目录注入并恢复全量绿灯；最终不触碰真实 APPDATA。
- 提交：`42e4eea test(report): replay 5-vs-4 quote caches through desktop and report paths`、`602b983 fix(test): scope quote cache replay to explicit data dirs`（均本地，未 push）。

### 5.2 C-05 供应商一侧失败/恢复注入（已覆盖，限定：本地受控上游）
- 新增测试：`core::source_registry::tests::source_router_handles_real_local_provider_faults_and_degrades`（`b07afd2`）。测试在 `127.0.0.1:0` 启动真实 TCP 上游，按真实 HTTP 协议依次返回：429 Too Many Requests、200 但 `Content-Length` 不符的半包、延迟超过客户端 200ms 的超时响应、503 Service Unavailable；provider 闭包用真实 `ureq` HTTP 调用并解析 JSON，再由生产 `SourceRouter::route_at` 执行。
- 断言：主源 `eastmoney` 失败后自动切备源 `legu` 成功；连续三次失败后熔断，下一次调用 `skipped_circuit_open` 只走备源；当所有在线端点均返回 503 时，路由降级到 SQLite 快照（`sqlite_local`、`stale=true`）。定向测试 1 passed（0.41s）。
- **边界**：本地 loopback 受控故障注入，不是公网供应商实时故障/真实网络代理；未验证外部供应商实际 SLA/抖动。仍不宣称“真实联网供应商故障”通过。
- 提交：`b07afd2 test(router): inject real local provider HTTP faults and verify fallback`（本地，未 push）。

### 5.3 罗盘有效性：ERP 时效/评估截止/交易日历交叉校验（B-29 已覆盖；B-06/B-07 仅确认既有夹具，真实数据入口仍开放）
- **B-29**：新增 `core::trading_calendar::tests::persisted_calendar_cross_check_reports_missing_and_extra_kline_days`（`5ddc169`）：经真实 `load_year(&root, 2026)` 将内置 2026 日历原子写入隔离目录，再 `TradingCalendar::load_years` 重新加载；构造 K 线日期（缺 `2026-03-02`、多休市日 `2026-02-17`）驱动 `cross_check_kline`，断言报告 `checked=true`、`mismatch_count=2`、两个错日均为 `DayStatus::Unknown`。定向测试 1 passed。**限定**：K 线日期为从真实内置日历派生的 fixture，未对生产库抓取的实时全量 K 线逐日对照；不宣称生产数据全量交叉验收。
- **B-06/B-07**：复跑既有 `erp_requires_a_recent_common_date`、`assessment_uses_independent_eval_cutoff_and_blocks_incomplete_history`、`out_of_range_pe_and_dividend_are_rejected`（均在隔离灯具数据上、定向/全量测试通过），确认“共同日落后 20 天 => 无 ERP + R_HISTORICAL_SNAPSHOT”“PE 20000/股息 60 超域被拒”“评估日独立 + 历史未覆盖阻断”逻辑成立；**未新增真实/存档数据入口验收**，可靠 PIT 发布时间仍缺，故 B-06/B-07 在账本保持仍开放。
- 附带修复测试日期漂移：`core::hs300::tests::evidence_builder_joins_pit_constituents_weights_breadth_flow_announcements_and_partial_coverage` 在跨过 2026-12-16 零点后，新库 v3 `applied_at` 变为 2026-12-17 导致固定 as_of 夹具变 partial；`d522d37` 在该测试夹具中将 `schema_migrations` v3 applied_at 固定为 2026-12-16，不改生产代码。

### 5.4 第 2 步真实桌面壳 E2E（仍 NOT_RUN；已尝试 CUA 但未交互）
- 只读环境核对：安装的 `E:\Shisui\Shisui.exe` FileVersion/ProductVersion **1.5.2**（23,738,368 B）；系统已有一个 Shisui 进程（PID 23616，路径 `E:\Shisui\Shisui.exe`，窗口标题 `com.shisui.desk-siw`，本轮未终止/重启它）。
- Computer Use 探测：`cua.getCapabilities()` 报告 Windows、`sessionLocked=false`、`accessibility=true`、`screenRecording=true`、`systemInput=false`；`cua.listApps()` 仅返回 DSH NEXT、SodaMusic、ZCode、TextInputHost、ApplicationFrameHost，**未列出 Shisui 的可见窗口**；尝试 `cua.getApp("E:\Shisui\Shisui.exe")` 连接已运行实例在 120 秒内超时（无窗口/无响应）。未向应用发送任何键盘/鼠标输入，未导入文件、未 OCR、未改持仓/数据目录。
- 结论：启动/托盘/单实例/窗口状态、原生选择器+导入落盘、真实 OCR、16:10 计划任务与报告、IME/剪贴板、更新弹层**全部未执行 (NOT_RUN)**；不能用已有 `--serve` 冒烟或 WebView 单元测试替代。

### 5.5 本轮全量门禁与提交
- `powershell -NoProfile -NonInteractive -ExecutionPolicy Bypass -File scripts\test.ps1 -Smoke` → `TEST_OK`（`GATE_EXIT=0`）：Rust **539 passed / 0 failed / 1 ignored**，helper **6 passed**；Node 各套件合计 **197 passed / 0 failed**；clippy 通过；增强真实进程 smoke 全部输出 `*_OK`（含 `SERVE_QUOTE_SHORT_CACHE_5_OK`、`SERVE_REAL_CONNECTION_CAP_OK`、`SERVE_REAL_HEADER_TIMEOUT_OK elapsed=10.0s`、`SMOKE_OK`）。日志：`target/step1b-gate.log`。
- 新增本地提交（均未 push，版本保持 **1.5.2**）：`42e4eea`、`b07afd2`、`5ddc169`、`602b983`、`d522d37`；以及随本记录更新的文档提交。`origin/main` 仍为 `59dbd71`，`main` 本地领先（含前轮未推送功能提交）。
- 更新后账本统计：**92 行 = 已覆盖 35 / 仍开放 48 / 明确不做 9 / 无法确认 0**（A 26: 7/16/3/0；B 38: 21/15/2/0；C 24: 7/15/2/0；D 4: 0/2/2/0）。本轮 C-05、C-06、B-29 改已覆盖（各自限定见上）；B-06/B-07 保持仍开放。
- 仍未完成/保持开放或 NOT_RUN：B-04（盘前/盘中真实时间入口）、B-06/B-07（真实或存档数据入口/PIT）、B-17（重复证券末行覆盖语义待拍板）、Step2 真实桌面壳 E2E（全部 NOT_RUN）、隔离 VM 矩阵（清单已交付未执行）、真实联网 300 股广度/实时供应商故障、D-01 `recover/qoder-floating-ui` 只读评审。

## 6. 第 2 步真实桌面壳 E2E 补记（2026-12-17 01:16–01:48，部分完成）

- 本节取代 §5.4 中“全部 NOT_RUN”的旧状态（§5.4 保留为首次 CUA 尝试的历史记录）。本轮经 Windows MCP Snapshot 在托盘溢出区找到「拾穗 · 持仓参谋」，点击恢复真实 1.5.2 桌面窗口（WebView2 内容、侧栏 v1.5.2），随后在真实安装 `E:\Shisui\Shisui.exe`（PID 23616）上操作。
- **PASS（仅以下子集）**：① 托盘隐藏 → 点击托盘图标恢复 → 正常窗口（Normal 1467×1023）；点击最大化 → Maximized 2576×1408；`win+down` 恢复 Normal；点击最小化 → 窗口隐藏、PID 23616 Responding、MainWindowTitle `com.shisui.desk-siw`；再次 `Start-Process E:\Shisui\Shisui.exe` 第二进程 exit 0、进程数保持 1、原窗口恢复（单实例）→ 测试后再次最小化回托盘态。② 只读 `Get-ScheduledTask`：任务 `Shisui Daily Report` State=Ready，Action=`E:\Shisui\Shisui.exe --report`，NextRunTime 2026-12-17 16:10、LastRunTime 2026-12-16 16:10、LastTaskResult=0；真实 APPDATA `reports` 中 `report_20261216.md`/`latest.md` 9763 B、时间 2026-12-16 16:10:26，`last_run.txt` OK，共 21 份历史报告；UI 每日研判显示自动任务已开启/最近一次运行成功/最近成功报告 2026-12-16。③ 设置 → 关于显示 v1.5.2；点击「检查更新」实际打开「软件更新」模态（步骤 1 检查/2 确认版本/3 校验/4 安装），显示「已是最新版本 当前 v1.5.2」；关闭弹层，未下载/安装。④ 持仓 → 导入 → 原生「打开」对话框选择临时 `holdings-preview.tsv`，真实预览显示来源/新增 1 更新 0/行 `510300 测试ETF 3.9 100`，状态「解析完成·1 行（未合并）」；未点「合并到持仓」，Esc 关闭。⑤ 导入 → 选择持仓截图 → 原生选择临时 `holdings-ocr.png`，真实 OCR 在约 12 秒后输出 **8 行文本**，原始识别含 `510300 测试ETF 100 3.900`，预览填入代码/名称/成本/份额；显示待核对 1 行、「已核对」未勾选；未合并，Esc 关闭。⑥ 真实剪贴板粘贴中文 `测试粘贴` 进持仓搜索框，UI 树 value 确认，Ctrl+A/Backspace 清空；恢复测试前剪贴板文本（`测试`）。
- **NOT_RUN（仍开放，不改变账本统计）**：实际点击合并/导入落盘（B-11/C-19）、OCR 失败批次原图保留/旧请求/取消重选/逐行核对后合并（B-08）、创建/关闭/迁移任务、立即生成报告/失败降级、打开报告文件夹（B-12/B-13）、全屏 F11、托盘右键退出菜单、原生 IME 组合候选、读屏、AI/研报工作台真实页面点击、DPI 125/150%、非 UTC+8、第二用户/VM。更新仅无更新路径，真实可用更新的安装/重启弹层未重测（用户实测 C-16 另记）。
- 数据安全：真实用户账户下**未点击任何保存/合并按钮**；未改持仓，未手动触发任务/报告/更新；结束时应用最小化回托盘隐藏，PID 23616 Responding=True。截图/夹具保存在 `target/e2e-*.png`、`target/e2e-fixtures/`（未跟踪、含个人数据不提交）。
- 完整实机记录见 [desktop-e2e-2026-12-17/report.md](../desktop-e2e-2026-12-17/report.md)。相关账本行（B-08/B-10/B-11/B-12/B-13/C-14/C-17/C-19 等）追加本子集证据但状态保持仍开放；账本统计仍 **92 行 = 已覆盖 35 / 仍开放 48 / 明确不做 9 / 无法确认 0**，§8 仍 11 项 `[ ]`。
