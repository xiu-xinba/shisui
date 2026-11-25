# 拾穗 · 交付计划

> 最后更新：2026-11-25
> 本文件是交付顺序与范围的单一来源；设计细节见 `docs/design/`、`docs/rules/`、`docs/acceptance/`。
> 状态：`进行中` / `待开始` / `条件触发` / `顺延` / `不做` / `已完成`。
> 计划变更需在对话中确认后更新本文件；每项改动仍按独立提交、复核后进入下一步。

## 0. 当前基线

- 已发布版本：**1.3.14.1**（四段 bug-fix；本机更新源 + `main`，未建 tag）；上一版 1.3.14。
- 1.3.14.1 构建：提交 `15a4f56`，SETUP 25,094,083 B，SHA256 `b6beb44a014c6d36fa34329132b63ec8f44b4fb1b80ea7be13ed93bdeb75e983`；运行期版本已验证 1.3.14.1。
- 代码基线：P1a `--serve` 落地于 `2905aaf`；P1b 已完成并复核于 `da231f5`（bridge/adapter）+ `0b3d00f`（shell），HEAD `0b3d00f`。
- 版本策略：功能轮升三段位并归零 `installer/version.4th`；微内容轮只升四段；四段版本不建 tag/Release，只 push `main`。
- 当前不 bump 版本；是否发布在对应阶段验收后由总部署决定。
- 安装包不随包分发市场数据；数据目录 `%APPDATA%\ashare-quant` 升级不删。

## 1. 当前阶段

### P1b — 网页端接入 `--serve`（网页端）

**状态：复核通过（2026-11-25）**。提交 `da231f5` + `0b3d00f`；独立 Edge/CDP 15/16（唯一 FAIL 为无选中档案时的探针时序，截图与已存档案状态确认 Key 说明正常）；`scripts/test.ps1` TEST_OK。

**目标**：同一份 `src/` 支持 `tauri` / `serve` / `demo` 三态；serve 走本机 HTTP `/api/invoke`，不出现演示文案或演示回退；demo 与桌面行为不回归。

**范围**：`src/bridge.js`、`src/app.js`、`src/web-adapter.js`、`src/layout.css`（仅 chip 类名）。
**不做**：`src-tauri/**`、`installer/**`、版本/依赖/打包。

**验收**：
- runtime 三态判定正确；serve 的 401/403/连接中断有明确提示，不静默回退。
- 文件选择/解析、全屏在 serve 走浏览器本地委托；OCR、计划任务、安装更新在 serve 明确禁用/提示。
- serve 的 AI Key 不写入 localStorage；demo 的“读取即清洗”保持。
- Edge/CDP 实测：真实 `--serve` 下保存/读取持仓、AI 档案、报告文案、demo 回归；控制台无错误。
- `scripts/test.ps1` TEST_OK；`node --check` 通过。

**复核发现 / 后续**：
- **行情缓存仍写 `%APPDATA%`**：独立 E2E 把 `APPDATA` 指向临时目录、`--data-dir` 指向另一目录，结果 cache 文件全部落在临时 APPDATA，data-dir 只有 holdings/ai_config。P1b 报告的“未使用 APPDATA”只对持仓/AI/报告成立；P0.1 必须先做。
- **普通 http 无 token 页面**：adapter 不初始化，但 shell 仍显示 demo 页脚/重置，所有命令被拒绝；与任务书“file:// 或普通静态托管”不一致。列为 P3：恢复 adapter 或显式进入不支持态并隐藏 demo 控件。
- serve 报告卡副标题仍写“工作日 16:10 · Markdown”，与禁用的任务开关并存；文案小项，P3。
- P1b 已结束，软件端可以重建 release 二进制；数据层 UI 等 P0.2 契约。

### P1a.1 — serve 层拒绝 `set_daily_task`（软件端，P1b 后）

- 在 `--serve` 分支直接返回标准“`--serve 模式暂不支持：set_daily_task`”，不进入共享 dispatch。
- 桌面端行为不变；补 serve 测试。
- 理由：P1b 前端禁用只是第一道防线，避免任何漏调改动宿主机计划任务。

### P1b.1 — P1b 收尾（网页端，2026-11-25 复核通过）

**状态：复核通过**。提交 `fb08648`；普通 http/file/serve 独立 Edge/CDP 14/14 PASS；`scripts/test.ps1` TEST_OK。恢复普通 http demo 与 serve 卡副标题均已验证。

- 普通 http 无 token 的 demo 一致性：推荐恢复 demo adapter（与旧 web preview/任务书一致）；若坚持 file:// only，则必须进入显式不支持态并隐藏 demo 页脚/重置，不能显示必失败的 demo 控件。
- serve 每日研判卡副标题从“工作日 16:10 · Markdown”改为“计划任务仅桌面版”，与禁用的任务开关一致。
- 验收：file:// demo 回归；普通 http demo 正常（或显式不支持）；serve 仍无 demo 回退/localStorage；Edge/CDP 0 错误；`scripts/test.ps1` TEST_OK。

## 2. 数据层 2.0

### 2.1 目标与非目标

**目标**：从“每次去网站拿”升级为“本地事实基线 + 增量更新 + 多源校验 + 可追溯快照”。

**非目标**：
- 不做通用爬虫；不绕过登录/验证码/反爬；不高频抓取；不对外分发抓取数据。
- 不把全 A 股塞进安装包；不引入重型数据平台。
- 不多源取平均；不静默回退；不伪造日期。
- 不在未定契约前让网页端/软件端并行改同一文件。

### 2.2 P0 — 语义与隔离（先修结论，低风险）

| 项 | 交付 | 文件 | 验收 |
| --- | --- | --- | --- |
| P0.1 缓存根统一 | `cache_dir()` 改用 `store::data_dir()/cache` | `src-tauri/src/core/data.rs`、`core/store.rs` | `--serve --data-dir X` 后行情缓存只写 X；桌面默认路径不变（P1b 独立 E2E 已实证当前失败） |
| P0.2 Margin 缺失语义 | `Option<f64>` + `missing_fields`；报告/UI 显示“—” | `core/data.rs`、`core/report.rs`；P1b 后 `src/app.js` | 缺失不再变 0；旧缓存可反序列化；`chg20` 不足 21 行为 `None`；后端 `ebed002` 通过；UI `25d8cbd` 通过；组合 serve E2E 6/6；`missing_fields` 顺序不作契约 |
| P0.3 CSIndex 最新行 | 缺 PE/股息率写 `-1` 哨兵但保留行；`DividendInfo` 只在最新有效时生成；缓存 key v2 | `core/data.rs`、`core/valuation.rs` 测试 | 最新行缺失 → `SPREAD_LATEST_INVALID`，日期不回退旧值；`chg20` 必须用最早有效行（约 20 个交易日），不得用上一有效日 |
| P0.4 CI 补全 | 5 个 `node --check` + `web-import-model.test.js` | `.github/workflows/ci.yml`、`scripts/test.ps1` | 完成 2026-11-25（`c816919`）；`test.ps1` 同步 `update-ui.js` 检查；TEST_OK |
| P0.5 来源标注/文档 | 10Y 国债来源改“东方财富”；`data.rs` 头注释更新 | `core/data.rs` | UI/报告不再把东财标成“中债” |

**2026-11-25 批次复核**：P0.1/P0.3/P0.5/P1a.1 全部通过。P0.1 `0c70bbd` 独立 E2E：临时 APPDATA 为空、`--data-dir/cache` 12 个文件；P0.3 `976cc09` + `3df3d04`：最新行哨兵、`SPREAD_LATEST_INVALID`、`chg20` 改为约 20 个交易日窗口的最早有效值（测试 1.5 而非 0.2）；P0.5 `bd928fa`：`bond10.source=东方财富`；P1a.1 `ababcfe`：标准 unsupported。README 10Y 来源已同步。

**P0.2 是唯一会改前端数据形状的项**：后端 `ebed002` + 网页 UI `25d8cbd` 均通过；统一 `cargo build --release` 成功，组合 serve E2E 6/6（正常总览/研判、null mock 全部“—”、缺失提示、无 demo 存储、临时 APPDATA 空）。数据层 P0 全部完成（P0.4 `c816919`）；1.3.14.1 已发布。

### 2.3 P1 — 数据包 + Bronze + 日历（基础）

| 项 | 交付 | 验收 |
| --- | --- | --- |
| P1.1 源注册表 | `SourceSpec` 静态表：dataset、优先级、频率、许可、enabled；现有源接入，行为不变 | 唯一 ID/优先级/许可字段测试；无行为回归 |
| P1.2 原始归档 | 统一 `RawArchive` 钩子；`data_dir/raw/<provider>/<dataset>/<date>/<sha>` + meta；30 天滚动，解析失败保留；写失败不影响抓取 | K 线/PE/股息率/xls/净值可重放；不归档凭据/请求头/Key |
| P1.3 交易日历 | `calendar.rs` + 年度 `trading_days.json`；交易所通知生成，K 线交叉校验；`inferred` 标记 | 节假日不生成报告；与 K 线日期一致；跨年覆盖 |
| P1.4 CSIndex 指数日线主源 | 复用 `index-perf` 的 OHLC/成交额；CSIndex → 新浪 → 腾讯；399673/399006 明确不在覆盖内 | fixture + 实跑；与新浪容差内；失败回退 |
| P1.5 Pack v1 | 目录/manifest/JSONL；核心指数 + 持仓 ETF + bond/breadth/margin；离线读取、增量、回滚 | 断网启动显示历史/总览；manifest 校验；回滚成功；失败不切换 |
| P1.6 降级与离线 | `fetch_market` 区分必需/可选；涨跌家数加缓存；pack 兜底；UI 标 `local/cache/online` | 断网仍有总览；无 pack 时明确“未初始化”，不造假 |
| P1.7 Pack API + UI | `get_pack_status` / `get_data_health` / `update_pack` / `rollback_pack`；设置页状态 | 契约先定；网页端在 P1b 后实现 |

**关键设计决策**：
- 格式：**JSONL**（可选 gzip，`flate2` 已在 Cargo.lock）；SQLite 仅当 >500 标的/5M 行/频繁查询；Parquet 暂不需要。
- 目录：`pack/current.json` + `pack/packs/<pack_id>/` + `staging/`；pack 是历史事实基线，cache 只做当日暂存，raw 是 Bronze。
- manifest：`schema/pack_id/as_of/created_at/scope/parent/files[path,sha256,bytes,rows,min_date,max_date,source,license]/sources[]/quality/signature`。
- 更新：staging → 质量门禁 → manifest → 原子切换 `current.json`；保留最近 3 个 pack；失败不覆盖。
- 签名：v1 只做 sha256，`signature` 预留；分发/导入他人 pack 再启用独立 Ed25519 数据密钥，不复用更新密钥。
- 种子：安装包不带市场数据；最多带交易日历/标的元数据（<1MB，许可确认）；首次运行下载/离线导入。

### 2.4 P2 — 官方源 + reconcile + 健康页

**先 spike，再承诺**：
- SSE/SZSE ETF 列表：公开查询当前返回 0 行，需重新抓有效 fixture 并核对条款。
- ChinaBond 10Y：常见 GET 返回错误 HTML，可能需会话/JS；先验证访问方式。
- 国证指数 CNI（399673/399006）：CSIndex 实测 0 行，需官方覆盖。
- 基金公司净值：先覆盖 2–3 家持仓 ETF 管理人，页面异构，需逐家 fixture。

**已确认可提前的官方源**：
- CSIndex `index-perf`：000001/000016/000300/000905 实测含 `open/high/low/close/changePct/tradingVol/tradingValue/peg`；P1.4 接入。
- CSIndex PE/股息率：已在生产使用，算官方源；P2 再新增至少 1 个官方源，达到“≥2 个官方源”。

**P2 交付**：
- 官方 adapter（按 spike 结论选 2–3 个）+ fixture/失败回退。
- reconcile：同日同字段容差、冲突记录、不平均、优先级、UI 原因码。
- 数据健康页：按数据集/源展示最新日期、stale/conflict、raw 归档、pack 版本、质量失败。

### 2.5 P3 — 扩展

- 报告/证据快照引用 pack hash。
- 定时增量 ETL 使用交易日历。
- ETF 份额/基金持仓/宏观扩展；PIT 字段（`published_at`）。
- P4（可选）：官方公开文件的定向采集器；不做通用爬虫。

### 2.6 数据源方向（摘要）

- 指数日线：CSIndex（000001/000016/000300/000905）→ 新浪 → 腾讯；399673/399006 待国证/深交所。
- 指数 PE：CSIndex `index-perf`。
- 指数股息率：CSIndex `indicator.xls`（约 20 个交易日）。
- ETF 日线：新浪 → 腾讯；官方交易所行情 P2 spike。
- ETF 净值：东财 `pingzhongdata` → 基金公司（P2，2–3 家）。
- 10Y 国债：东财 → 中债（P2 spike）；在官方接入前来源标注必须写“东方财富”。
- 两融：东财 → 交易所（P2/P3）。
- 涨跌家数：东财 → 乐咕；无单一官方聚合，P3 可考虑全市场派生。
- 交易日历：交易所年度通知 → K 线推断（标记 inferred）。

### 2.7 质量门禁（摘要）

- schema、完整性、唯一性、范围、跨字段、跨源、时效、pack 校验。
- 最新日缺失/域外/冲突 → `LATEST_INVALID`/`CONFLICT`，不回退旧值；历史坏值过滤并记录。
- 多源冲突不平均；关键字段最新日冲突宁可 `missing`，UI 明示。
- CI 跑 fixture/parser/门禁/manifest/回滚，不跑真实网络；运行期跑时效/冲突/范围/日历；失败隔离到 `quarantine/`，保留上一版 pack。

### 2.8 数据层验收

- 断网启动可用 pack 展示历史与总览；UI 显示 pack 版本/as_of/本地或在线。
- 至少 2 个官方源（CSIndex + P2 新增 1 个）有 fixture 与失败回退。
- 多源冲突不平均，有原因码与 UI 呈现。
- 原始响应可重放；manifest 有 sha256/来源/as_of/许可。
- `cargo test`、`node --test`、`scripts/test.ps1`、CI 全绿；clippy `-D warnings`。
- 安装包体积增量有实测与说明；升级不删数据。

## 3. 顺延 / 条件 / 不做

### 顺延
- **原 P2：上传 / OCR / SSE 热刷新 / 桌面互斥**：排在数据层 P2 之后；数据正确性优先于开发便利。
- P1b 已合并；数据层 UI（pack 状态/健康页）在 P0.2 契约后开始。

### 条件触发（不排期）
- app.js 按页面渐进抽取：下次重做某页时抽该页 render/wire；不整体拆 IIFE。
- `core/data.rs` / `main.rs` 再分层：新增数据源或继续膨胀时。
- 复杂命令按需 typed args：不做全局 typed router。
- P1b 收尾：普通 http 无 token 的 demo 状态（恢复 adapter 或显式不支持并隐藏 demo 控件）；serve 报告卡副标题“工作日 16:10”与禁用任务开关的文案统一。

### 明确不做
- Authenticode 代码签名：保留 Ed25519 清单签名 + `UPDATE_SIGNING.md` 的 SmartScreen 取舍；公开分发再议。
- 跨平台：Windows-only 是有意（DWM/NSIS/计划任务/WebView2）。
- 为行数做高风险大重构。
- “修复 ureq 阻塞 async”：6 个调用点都在 `spawn_blocking` 内，当前无此问题；新增网络调用必须进 `spawn_blocking`。

## 4. 会话分工与文件所有权

| 工作 | 软件端 | 网页端 | 总部署（我） |
| --- | --- | --- | --- |
| P1b | — | `src/bridge.js`、`app.js`、`web-adapter.js`、`layout.css` | 复核 + Edge/CDP 验收 |
| P0.1/P0.3/P0.5 | `src-tauri/**` | — | 复核 |
| P0.2 | 后端 Option/missing | P1b 后 `src/app.js` | 定 JSON 契约 |
| P0.4 | — | — | `.github/workflows/ci.yml`、`scripts/test.ps1` |
| P1.1–P1.4 | `src-tauri/**` | — | 复核、契约 |
| P1.5–P1.7 | pack 核心/降级/API | pack 状态/设置/健康 UI | 命令契约、复核 |
| P2 | 官方 adapter/reconcile | 健康页/冲突呈现 | spike 结论、复核 |
| P3 | ETL/扩展 | 报告引用 pack hash | 发布 |

**规则**：
- 同一文件同一时刻只允许一个会话修改。
- 跨端改动先定接口契约（P0.2 Margin JSON；P1.7 pack 命令）。
- 版本号、构建、发布、push 只由总部署执行。
- P1b 已提交并复核；P1b.1 只改 `src/`，软件端数据层只改 `src-tauri/`，可并行；同一文件仍不得并行。
- release 二进制已可重建；后续每次发布前用隔离 `APPDATA` + `--data-dir` 验证。

## 5. 开放问题（5 个）

1. **安装包是否带种子 pack？** 推荐不带市场数据；最多带日历/标的元数据（<1MB，许可确认）；首次运行下载/离线导入。
2. **pack 格式？** 推荐 JSONL（可选 gzip）；>500 标的/5M 行/频繁查询再评估 SQLite；Parquet 暂不需要。
3. **官方源先做哪些？** CSIndex 日线立即上；P2 先 spike SSE/SZSE ETF 列表、ChinaBond、国证 399673，再选 1 个落地；基金净值先覆盖 2–3 家。
4. **是否现在签名？** v1 只做 sha256，`signature` 预留；分发/导入他人 pack 再启用独立 Ed25519 数据密钥。
5. **交易日历更新责任？** 交易所年度通知生成 JSON，K 线交叉校验；跨年手动更新一次；失败回退 `inferred` 并标记。

## 6. 发布节奏

- **1.3.14.1**：已发布（2026-11-25）；四段 bug-fix，`installer/version.4th=1`，不建 tag/Release，只 push `main`。
- **1.3.15**：P1 数据包/离线/健康页通过复核后发布；三段功能轮，`version.4th=0`。
- **1.4.0**：ETF 决策罗盘（宽基 + 红利低波；四问/情景/决策日志/回测门槛）。
- **1.5.0**：上证 50 研究卡（手工/CSV 财报、行业模板；无买卖信号）。
- **1.6.0**：沪深300 + point-in-time 成分 + 财报/公告管线评估 + ETF 份额/广度。
- **1.7.0**：纳指 100 独立海外域。
- **2.0.0**：以上全部完成后发布，作为产品完成度里程碑（统一报告/AI 证据解释/年度复盘/最终 UX）；**不是一次性大重构**，2.0 时架构与功能已在 1.x 小步落地。
- 三段功能轮发布时 `version.4th=0`；同轮微修走四段 `.1/.2`。
- 中间验证用隔离 `APPDATA` + `--data-dir` 跑 release exe，不覆盖安装版、不提前发布。

## 7. 产品 2.0 路线（2026-11-25 评审通过）

**总原则**：2.0 是产品完成度标签，不是大爆炸重构。数据层先收口（1.3.15），ETF 罗盘先验证决策框架（1.4.0），个股/沪深300/海外逐域增量；不统一评分、不做交易指令、不承诺收益。`core/data.rs` 暂不整体搬迁；数据层保留 `core/data` + 新增 `core/pack`/`core/health`，决策层再加薄的 `core/evidence`/`core/compass`/`core/etf`/`core/stock`。

### 7.1 1.4.0 ETF 决策罗盘（2.0 的第一块，不含个股/海外）

- 范围：沪深300、上证50、中证500、创业板、科创50、红利低波；每指数用代表性 ETF 规则（规模/流动性优先，展示替代 ETF），不随意指定。
- 可用指标：PE/PB/股息率/ERP、点位/PE 分位、MA200、月/周 MACD、量能分位、折溢价/跟踪/费率/规模/流动性、两融。
- **暂不承诺**：指数加权 ROE/盈利增速/分红率、ETF 份额/净申购、全市场 % above MA200——先标 `missing`，等数据契约；不得先画 UI 再找数据。
- 输出：四问（估值/质量/趋势量能/纪律）→ 情景 + 触发条件 + 反事实 + 风险预算；状态名中性化（低估未确认/低估确认/合理持有/高估收紧/趋势破坏），不输出系统批次比例。
- 决策日志：用户自己记录期限、风险预算、计划批次、触发条件、反事实、复盘日期；系统不代填。
- 准入门槛：先做数据就绪矩阵 + 复权/总收益、月/周线构造、阈值/状态机、walk-forward 回测（成本/滑点/分红/牛熊震荡/样本外）；不通过就只展示证据，不出阶段结论。

### 7.2 1.5.0 上证 50 研究卡

- 50 只，只做研究卡，不做买卖信号；行业模板覆盖银行/保险/券商/周期/消费。
- 财报先手工/CSV 导入（复用 `research.rs`）；Tushare/Baostock/CNINFO 只做 spike，先核许可、字段、PIT、追溯调整，不做通用爬虫。
- 输出质量卡/估值卡/行业卡/风险卡/缺口卡；结论用“值得研究/需要更多证据/不在能力圈”，不用“买入”。

### 7.3 1.6.0 沪深300 + 自动化 + 历史成分

- point-in-time 成分，避免幸存者偏差；财报/公告管线经 spike 后接入；ETF 份额/净流入、广度（% above MA200）在本轮补齐数据源后再上。
- 不把回测当未来；所有规则 walk-forward、样本外。

### 7.4 1.7.0 纳指 100 独立海外域

- 美股指数估值、美债 10Y、汇率、QDII 溢价、时区；独立页、独立风险提示。
- 不复用 A 股 PE/股息/股债差；不混入 A 股罗盘。

### 7.5 2.0.0 产品完成度里程碑

- 统一报告引擎按域组装；AI 只解释证据，禁止加减仓/仓位百分比/买卖时点；年度复盘；最终 UX/术语表/可解释性收口。
- 所有域已通过 1.x 小步发布；2.0.0 不引入大重构、不一次性搬 `app.js`/`data.rs`。

### 7.6 已定取舍

| 问题 | 决定 |
| --- | --- |
| 2.0 是否含个股 | 不含；1.5.0 再上上证50 |
| 个股先上证50 还是沪深300 | 上证50（1.5.0），沪深300 1.6.0 |
| 纳指100 时机 | 1.7.0，独立海外域 |
| 财报数据 | 先手工/CSV；自动源 spike 后决定 |
| 罗盘输出 | 情景/条件/反事实/风险预算；批次比例只作 用户自定义计划 |
| 合规措辞 | 决策辅助/情景分析/证据整理，不写投资建议 |
| 数据包与 2.0 顺序 | 数据层 1.3.15 先完成，再开 1.4.0 |

### 7.7 风险闸门

- 技术指标必须用复权/总收益序列；月/周线、分红、ETF 跟踪误差先定口径。
- 历史底部/顶部观察不能直接当阈值；事前规则 + walk-forward + 样本外，不通过不出阶段结论。
- 无数据就 `missing`，不代填、不把旧数据当当日；ETF 质量/份额/广度数据源未落地前不承诺。
- 不统一评分、不做交易指令、不承诺收益、不做通用爬虫。

## 8. 2.0 后续工作 / 防遗忘清单

- [ ] 2.0 研究 spike：数据就绪矩阵（指标→源→频率→许可→缺失策略）、复权/总收益与月/周线口径、阈值/状态机、walk-forward 回测方案。
- [ ] 1.4.0 ETF 罗盘：四问、情景/触发/反事实/风险预算、决策日志、代表性 ETF 规则、证据/缺口/日期、回测报告。
- [ ] 1.5.0 上证50 研究卡：手工/CSV 财报、行业模板、质量/估值/风险/缺口卡；无买卖信号。
- [ ] 1.6.0 沪深300/PIT/自动化：财报/公告管线 spike、历史成分、ETF 份额/净流入、广度。
- [ ] 1.7.0 纳指100：美股估值/美债/汇率/QDII 溢价/时区，独立域。
- [ ] 2.0.0：统一报告/AI 证据解释/年度复盘/术语表/最终 UX；仅在所有域完成后。
- [ ] 术语表与新手解释：PE 分位、ERP、MA200、折溢价、跟踪误差、风险预算。
- [ ] 决策日志导出/复盘提醒（本地，不构成建议）。
- [ ] 数据健康页与 pack 状态在罗盘页可见（1.3.15/1.4.0 契约）。
- [ ] 暂不做：统一评分、短线/日内、预测点位、通用爬虫、全 A 股、自动下单、收益承诺。

## 9. 变更记录

- **2026-11-25**：建立本计划；批准 P1b、P1a.1、数据层 2.0（P0 语义 → P1 数据包 → P2 官方源），原 P2 上传/OCR/SSE 顺延；确定 JSONL、无种子市场数据、CSIndex 日线优先、独立数据密钥后置、官方源 spike-first。
- **2026-11-25**：P1b 复核通过（`da231f5` + `0b3d00f`）；确认 `--data-dir` 未隔离行情缓存（P0.1 优先），普通 http demo 状态与 serve 报告卡文案列为 P3。
- **2026-11-25**：新增 P1b.1 收尾与发布节奏；1.3.14.1 在 P0.2 后、1.3.15 在 P1 数据包后。
- **2026-11-25**：P1b.1 复核通过（`fb08648`）；普通 http demo、file demo、serve 卡副标题 14/14 独立通过；`--data-dir` 缓存问题仍由 P0.1 处理（软件端已提交 `0c70bbd`，批次未回报）。
- **2026-11-25**：软件 batch 复核：P0.1/P0.3/P0.5/P1a.1 全部通过；P0.3 `chg20` 修复合入（`3df3d04`，约 20 个交易日窗口的最早有效值），README 10Y 来源同步。
- **2026-11-25**：P0.2 后端 `ebed002` 通过（Option + missing_fields、margin2 缓存、报告“—”）；网页 UI `25d8cbd` 通过（null→“—”、真 0 保留、缺失中文提示）；统一 release build + 组合 serve E2E 6/6。
- **2026-11-25**：P0.4 CI 完成（`c816919`：5 个 web 运行时语法检查 + web-import 测试；`test.ps1` 同步 `update-ui.js`）；数据层 P0 全部完成，开始 1.3.14.1 发布。
- **2026-11-25**：1.3.14.1 发布完成。构建提交 `15a4f56`；SETUP 25,094,083 B，SHA256 `b6beb44a014c6d36fa34329132b63ec8f44b4fb1b80ea7be13ed93bdeb75e983`；本机更新源 `latest.json` 已指向 1.3.14.1 并签名；运行期 `get_app_status.version=1.3.14.1`；push `main`（未建 tag）。
- **2026-11-25**：2.0 方向评审通过：**小步发布，最后再标 2.0.0**；数据层 1.3.15 → ETF 罗盘 1.4.0 → 上证50 1.5.0 → 沪深300/自动化 1.6.0 → 纳指 1.7.0 → 2.0.0 完成度里程碑。1.4.0 只做 ETF；个股 1.5.0；不统一评分、不做交易指令、不承诺收益；先数据就绪矩阵/复权口径/walk-forward 回测，再写罗盘；决策日志与术语表列入后续清单。
