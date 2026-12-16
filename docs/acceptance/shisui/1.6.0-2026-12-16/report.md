# 1.6.0 规格与数据源实现验收记录（待用户确认是否发布）

- 日期：2026-12-16（Asia/Shanghai）
- 版本：保持 `1.5.1`；未改 Cargo/tauri/installer/version.4th，未建 tag/Release，未 publish，未 push 功能提交。
- 起点：`origin/main=2adaeae`（T3 推送后 CI run `49779875632` **success**，含 render-boundary 套件）。
- 状态：已按用户确认的 Q1–Q8 与计划 §5.1 实现并本地提交；待用户决定是否发布 1.6.0。

## 1. 交付摘要

- **T5**：`core/data.rs` 拆为 `core/data/{mod,http,cache,kline,macro_feeds}.rs`（纯移动 + 可见性调整，外部 `core::data::*` 导出保持）；独立提交先过 clippy/test/smoke。
- **schema v3**：严格 PIT 财报版本表 `stock_financials_versions` + 研究表 `index_constituents`、`index_weights`、`etf_share_daily`、`stock_daily_adj`、`index_breadth_daily`、`announcements`；v2→v3 迁移备份/失败中止/幂等/`DATABASE_SCHEMA_TOO_NEW`。
- **数据源**：CSIndex 当前成份/权重 `.xls` + 手动/CSV 调整事件；SSE 官方 ETF 份额精确十进制 + 有条件份额变动/估算净流入；东财 `fqt=1` 个股前复权日线 + HS300 成分等权 % above MA200；opt-in 巨潮公告元数据（不抓 PDF）。
- **自动化与 UI**：新增 `--sync-research`/`--import-constituents`；`--report` 追加只读沪深300研究段且失败不阻塞；新增 `get_hs300_research`/`sync_research_data`（commands/wrapper/main/web-adapter 契约闭环）；研判页新增只读「沪深300研究」页签；保留既有单一 16:10 `Shisui Daily Report` 任务未改，未新增/默认创建计划任务。
- **Pack**：`import_pack_to_db` 支持新数据集；Pack `StockFinancials` 同时写版本表；非 qfq 日线/非法字段拒绝并回滚事务。

## 2. 本地提交链（`origin/main..HEAD`，均未 push）

| 提交 | 说明 |
| --- | --- |
| `6542451` | docs(plan): confirm 1.6.0 scope with Q1-Q8 and record T3 CI success |
| `d1e1242` | refactor(data): T5 纯移动拆分 core/data.rs |
| `b9bd164` | feat(db): schema v3 PIT 财报版本与新研究表 |
| `51db200` | feat(sources): CSIndex 当前成份/权重+手动 CSV、SSE 份额/估算流（含 HTTP 二进制/POST 守卫、DatasetId 与研究源注册） |
| `5f6a9a8` | feat(research): 东财前复权日线解析/存储 + HS300 MA200 广度 |
| `3acce7c` | feat(announcements): opt-in CNINFO 元数据/CST/去重/元数据哈希 |
| `7a7dd1c` | feat(research): 只读 Hs300Evidence 聚合与同步编排 |
| `303e822` | feat(pack): 新研究数据集导入与财报版本表 |
| `517c93c` | feat(automation): CLI --sync-research/--import-constituents 与 --report 追加只读段、来源注册 |
| `cf94c97` | feat(ui): 只读沪深300研究页签、两个新命令注册与 web-adapter demo/拒绝分支 |
| `fa7b124` | chore(research): 清理临时 allow(dead_code)、clippy 修复 |
| `aa75a91` | fix(announcements): CNINFO orgId 查询解析（否则仅代码查询为空） |
| 文档提交（本记录） | docs(1.6.0): 实现验收、PLAN/CHANGELOG/README 与计划状态更新 |

> 说明：CSIndex 与 SSE 两个数据源在第 `51db200` 个源码提交中一并落地（共享数据源注册/HTTP 辅助设施）；广度、公告、证据、Pack、CLI、UI 均为独立提交。

## 3. 契约、PIT 与迁移/回退

### 3.1 SQLite schema v3 与迁移/回退步骤（Q5）

1. 打开库先读 `schema_migrations` 最大版本；大于 3 返回 `DATABASE_SCHEMA_TOO_NEW`，旧程序不会写新库。
2. `applied < 3` 且旧库存在时先 `VACUUM INTO <data_dir>/shisui.db.pre-v3.bak`；若备份路径已存在但不是非空文件、或 `VACUUM INTO` 失败，立即中止迁移（保留 v2 原库与备份策略，不继续 DDL）。新库（applied=0）无需备份。
3. 事务内建 v3 新表，把 v2 `stock_financials` 中 `disclosed_at` 非空的行复制进 `stock_financials_versions` 作为当时的已知版本，写入 `schema_migrations(version=3)` 再提交；任一步失败回滚，版本保持 v2。重复打开幂等，不重复迁移/覆盖版本。
4. 迁移测试：`v2_to_v3_migration_backs_up_copies_versions_and_marks_pre_v3_cutoff_partial`、`v3_migration_failure_aborts_and_preserves_v2_and_backup`、`v3_financial_versions_preserve_revisions_for_cutoff_queries`、`v3_research_tables_enforce_pit_and_exact_units`、`pack_import_accepts_research_datasets_with_pit_and_qfq_guards` 均通过；含备份文件非空、失败时 max(version)=2、旧行保留、阻塞表/DLL 失败回滚、恶意备份目录中止。
5. **已知不可恢复边界**：v3 之前被 v2 同期覆盖的旧修订版本无法从 v3 恢复；`knowledge_cutoff` 早于 v3 覆盖起点时 `query_stock_financial_versions_at` 返回 `coverage_partial=true`、`coverage_reason=Some("PIT_PARTIAL_RESTATEMENTS_BEFORE_V3")`（UI/报告/证据显示部分覆盖），不冒充完整历史；默认展示仍取最新可用。
6. **回退步骤**：停止桌面应用与 `--serve` 进程 → 保存当前 `shisui.db`（WAL 一并处理/停库后复制）→ 用迁移生成的 `shisui.db.pre-v3.bak` 恢复为 `shisui.db`（或运维既有备份）→ 以 v2 程序启动（v3 新表为加法，不删除旧表；若手工降级 SQLite 需同步删除 `schema_migrations` version=3 及 v3 新表，或直接恢复 pre-v3 备份最稳妥）→ 重新验证 v2 迁移/门禁。当前实现仅迁移测试使用隔离 fixture，**未触碰用户真实 `%APPDATA%` 数据库**。

### 3.2 CLI / 命令契约

- `Shisui.exe --sync-research [--as-of YYYY-MM-DD] [--sources csindex,sse,breadth] [--funds 510300,...] [--sources announcements --announcement-codes 000001,... --announcements-start/end ...] [--data-dir <隔离目录>]`：写 `reports/research_sync_last.json` 并打印 `SyncResearchReport { ok, as_of, generated_at, results:[{source,dataset,ok,rows,as_of,status,error}] }`；`announcements` 永不默认启用，无 codes 返回 `ANNOUNCEMENT_OPT_IN_REQUIRES_CODES`。失败不清空旧证据、不阻塞既有报告。
- `Shisui.exe --import-constituents <csv> --data-dir <隔离目录>`：CSV 必填 `con_code,effective_from,announced_at,observed_as_of,source`，`index_code` 可省默认 `000300`，`effective_to` 可空；拒绝非法日期、`effective_to<=effective_from`、`observed_as_of<effective_from`、缺 source/公告日，半开区间 `[effective_from,effective_to)`，`observed_as_of/announced_at` 晚于查询点不可见。输出 `{"ok":true,"rows":N}`。
- `--report`：保留既有报告内容与非交易日/目标日校验；末尾追加「八、沪深300研究数据（只读证据，非评分/非交易指令）」；DB 打开/证据构建失败只写 missing/原因，不抛出、不影响报告生成。
- Tauri/`--serve` 命令：`get_hs300_research({as_of?,knowledge_cutoff?})` 只读本地 SQLite；`sync_research_data({scope:"hs300"})` 默认 csindex+sse+breadth（公告永不由此触发），未知 scope 拒绝；均已登记 dispatch、wrapper、generate_handler，`tests/contract-sync.test.js` 通过；`web-adapter.js` demo 对 `get_hs300_research` 返回显式 `demo:true` / `DEMO_PREVIEW_NO_LOCAL_RESEARCH_DB` 的缺失对象，对 `sync_research_data` 明确拒绝写入。

### 3.3 数据口径（与 Q1–Q8 对齐）

- 成份：当前 CSIndex 快照（`effective_from=observed_as_of=文件样本日期`，`announced_at=None`）+ 手动/CSV 调整；`query_index_constituents_at` 要求 `effective_from<=as_of<effective_to`、`observed_as_of<=as_of`、公告日<=`knowledge_cutoff`；覆盖起点前/无已知记录为 `missing`；权重独立表/独立 `weight_as_of`，不混用日期；缺失权重为 null、不全为0。
- ETF 份额：SSE 官方字段 `STAT_DATE/SEC_CODE/TOT_VOL` 严格解析（字段改名/缺失/空结果显式错误），`total_shares_10k` 保留原十进制字符串；`available_at` 未到不可见；`provisional` 不估算；深市无已确认官方源保持 missing，不注册空占位。估算使用 `Δ份额(万份)×10000×当日单位净值`，仅在相邻交易日（交易日历判定）、最终份额、无拆分/合并标记、当日净值匹配且有效时给 `share_delta_10k`/`estimated_net_flow_cny`；否则对应 null + 原因（`PROVISIONAL_SHARES_NOT_FINAL`、`NO_PREV_SHARE_RECORD`、`NON_ADJACENT_TRADING_DAYS`、`SPLIT_OR_MERGE_MARKED`、`NO_UNIT_NAV`、`UNIT_NAV_DATE_MISMATCH` 等）；所有 UI/报告/证据/说明标注「份额变动估算，非官方净流入」。
- 广度：仅沪深300当日 PIT 成分等权 % above MA200；东财 `fqt=1` 前复权日线、每只 >=200 个有效收盘样本且最后样本日=`as_of`；按有效样本计算 `above/eligible`（百分比 0–100，`>` MA200），missing 不计入分母也不当未站上，eligible=0 时 above_count/pct 均为 null、status=missing；样本不齐为 partial 并输出 eligible/expected/missing_count；全市场 A 股广度未实现、保持 missing。
- 公告/财报：公告仅元数据，`announcementTime` 毫秒→UTC→Asia/Shanghai 日期；按 announcement_id 去重；`hash` 是标题/日期/链接/大小的元数据 SHA-256（不是 PDF 内容哈希），不下载/保存 PDF 正文；`knowledge_cutoff` 过滤 `announcement_at`，未启用/空结果 missing。财报按 `disclosed_at <= knowledge_cutoff` 取同期已披露版本；无披露日不入版本表；v3 覆盖起点前标 partial。

## 4. 验证结果

### 4.1 最终门禁（`scripts/test.ps1 -Smoke`）

- 命令：`powershell -NoProfile -ExecutionPolicy Bypass -File scripts\test.ps1 -Smoke`（最终日志 `target/t3/smoke-160-final.log`，文档提交前复跑于 CNINFO orgId 修复 `aa75a91` 之后）。
- 结果：`TEST_OK`、`SMOKE_OK`、`NO_HIDDEN_POWERSHELL_OK`、7 个安装器自检 `*_SELFTEST_OK`、`VERSION_INFO_OK 1.5.1`。
- Rust：**535 passed + 原生 helper 6 = 541 passed / 1 ignored**；`cargo clippy --offline --locked --all-targets -- -D warnings` 通过；Node：**10 套件 / 195 项全过**（基线 194 + 新增 1.6.0 HS300 UI 断言）；前端语法检查通过。
- 版本检查：Cargo/tauri/installer/version.4th 全部保持 1.5.1，无 tag/Release/发布产物改动。

### 4.2 隔离 live 验证（只写 `target/t3/*` 隔离目录，不触碰真实 APPDATA）

- **CSIndex + SSE**：`--sync-research --sources csindex,sse --as-of 2026-12-16 --data-dir target/t3/sync-smoke` 最终返回 `ok:true`：IndexConstituents 300 行（cons 快照日 2026-12-16）、IndexWeights 300 行（weight_as_of 2026-11-30）、EtfShares 510300 9 行（最新 STAT_DATE 2026-12-15，available_at=2026-12-15；对 as_of 2026-12-16 显式 stale，不当作 12-16 最终份额）。观察：前两次 cons 下载出现连接超时并作为 `missing` 显式返回（未静默回退），第三次成功；说明需关注该端点瞬态网络/限流风险。
- **手动 CSV 导入 + 广度**：`target/t3/constituents-test.csv`（600519、000001，effective_from=observed_as_of=2026-12-16，announced_at=2026-12-15，source=csindex_notice_test）经 `--import-constituents` 导入 2 行；`--sync-research --sources breadth --as-of 2026-12-16 --data-dir target/t3/breadth-smoke` 拉取东财前复权 320 根并计算：`ok:true, status:available, rows:2`（两只有效样本；未做全量 300 只联机）。
- **opt-in CNINFO 元数据**：初次仅 stock 代码查询返回空，补 orgId 解析后 `--sync-research --sources announcements --announcement-codes 000001 --announcements-start 2026-01-01 --announcements-end 2026-03-31 --as-of 2026-12-16` 返回 `ok:true, rows:30`，最新 announcement_at 2026-03-26；未下载/解析 PDF。
- **serve `/api/invoke` + headless Edge**：隔离 `--serve --port 19462 --data-dir target/t3/sync-smoke`；API 200 返回 constituents available/300、weights available/300、ETF fund stale/整体 missing、breadth/announcements/financials missing，缺口列表完整；cutoff 晚于 as_of 返回 `{"ok":false,"error":"KNOWLEDGE_CUTOFF_AFTER_AS_OF"}`。Edge 159.0.4402.55 CDP 7/7 检查通过：serve 页面加载隔离数据、只读页签展示 300/300 与缺失/估算口径、`refreshResearchReadOnly()` 不重写 HS300 只读槽位、demo `file://` 页面显示「演示/缺失状态」且无伪造数字、demo 手动同步被拒绝不写库。截图与证据：

![serve 隔离数据：沪深300研究只读证据](/D:/Desktop/code/just a demo/ashare-quant-tauri/docs/acceptance/shisui/1.6.0-2026-12-16/01-hs300-serve-evidence.png)

![demo 演示/缺失状态](/D:/Desktop/code/just a demo/ashare-quant-tauri/docs/acceptance/shisui/1.6.0-2026-12-16/02-hs300-demo-missing.png)

- 证据 JSON：`docs/acceptance/shisui/1.6.0-2026-12-16/browser-evidence.json`；说明：Edge 截图/API 检查在 CNINFO live 同步之前录制，故截图里 announcements 为 missing（符合当时本地库状态）；CNINFO live 结果见上条，未重录截图。

### 4.3 NOT_RUN（未执行/未声称）

1. 全量 300 只东财前复权抓取 + 300 股 MA200 联机（仅做 2 只手动成份 live；300 只单元/逻辑与 fixture 已测，耗时/限流未实测）。
2. 真实用户 `%APPDATA%` 数据库的 v2→v3 迁移与回退演练（仅在隔离 fixture 验证；未运行真实迁移，遵循不改用户库原则）。
3. 真实 Tauri/WebView2 桌面窗口、真实 16:10 Windows 计划任务 `--report` 完整联网运行（已测纯报告段、报告生成函数既有测试、serve+demo Edge；计划任务未改动）。
4. 08:45 晨间可选同步任务（按 Q4 延后，未实现/未创建）；Tushare/SZSE 官方份额实时接入、PDF 正文解析、全市场 A 股广度（均为后续项，当前保持 missing/未接入）。
5. 真实份额/当日单位净值齐全时的 live 估算净流入（估算公式/相邻交易日/净值日期校验仅在单测/fixture 覆盖；sync-smoke 无当日净值数据故 flow=null）；ETF 净值来源既有管线未在本次重新抓取验证。
6. 版本升级、release 构建/安装器打包、更新清单签名/发布、tag、push 功能提交（需用户明确确认后再执行；当前 `origin/main` 仍为 `2adaeae`）。
7. GitHub Actions 对 1.6.0 本地提交的 CI（未 push，故无远端 run；本地 `scripts/test.ps1 -Smoke` 已通过）。

## 5. 后续与待确认

- 计划 §8 与 PLAN §7.3/§13、CHANGELOG `[Unreleased]`、README 已更新；T5 先行已完成，T4 留待 1.6.0 发布后独立 worktree，T6 不排期。
- 待用户明确确认：是否按约定升 `1.6.0`（三段 1.6.0、`installer/version.4th=0`）并发布/签名更新源/建 tag/push 功能提交；是否排期后续项（08:45 默认关闭 opt-in 任务、Tushare 可选 provider、SZSE 二次 spike、PDF 解析、全市场广度）。
