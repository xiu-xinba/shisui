# 前序版本欠账账本（截至 v1.5.2 发布后）

- 核对日期：2026-12-16（Asia/Shanghai）；基线：`main` = `2ce3502`（v1.5.2 发布记录提交，`origin/main` 同步）。；2026-12-16 追加用户实测补记：C-16、C-23 更新为已覆盖，统计按行重算（证据见 1.5.2 验收记录第 5 节）。；2026-12-16 用户拍板后更新对应状态、决策快照与统计（实施结果另行更新）。；2026-12-16 本轮本机补测后更新 B-02/B-05/B-30 为已覆盖并重算统计（见验收 backlog-local-verification-2026-12-16）。
- 核对范围：1.5 以前版本应交付/已承认的欠账、旧验收 `NOT_RUN`、旧审查 P2/P3 残留、`attempt-08..16` 与 UI evidence-ledger 的未执行项、`recover/qoder-floating-ui` 分支、第二 Windows 用户与代码签名决策。不含 1.5.2 之后新需求；不改任何历史验收报告原文、不改生产代码/版本/安装器/发布产物。
- 核对方式：交叉阅读 `docs/PLAN.md`、`CHANGELOG.md`、`git log`/`git branch`、全部 `docs/acceptance/shisui/**` 报告、当前源码与测试后逐项定状态；**没有把「代码/反例测试完成」直接当作真实入口关闭**。

## 状态口径

- **已覆盖**：有可复核实现 + 可复核验证（提交/测试/发布记录/验收报告）支持关闭该条；不等于自动勾选 PLAN 复选框，§8 仍保持 `[ ]`，需用户确认后另行处理。
- **仍开放**：缺口当前存在；建议中标注需要「本机可做 / 仅文档 / 需网络或许可 / 需隔离 VM / 需第二用户 / 需桌面会话 / 需用户决策」。
- **明确不做**：PLAN 或既定决策已写明不做，不计为待补工作，但保留风险说明。
- **无法确认**：原要求口径或当前证据不足，不能判定完成或缺口；单列并提出需澄清点。
- 本表按“可核对条目”计，行间可能有同源关系（例如真实罗盘数据/回测/PIT 分散在 A-03、B-06、B-07、C-12），统计按行计；文末注明同源关系。

## 统计（按行）

| 分组 | 行数 | 已覆盖 | 仍开放 | 明确不做 | 无法确认 |
| --- | --- | --- | --- | --- | --- |
| A 路线图 / 数据层 2.0 / 顺延 | 26 | 7 | 16 | 3 | 0 |
| B 审查整改残留 / P2-P3 | 38 | 20 | 16 | 2 | 0 |
| C 旧 attempt / UI 证据 / 旧 NOT_RUN | 24 | 5 | 17 | 2 | 0 |
| D 分支 / 第二用户 / 明确边界 | 4 | 0 | 2 | 2 | 0 |
| **合计** | **92** | **32** | **51** | **9** | **0** |
## 2026-12-16 用户拍板与执行顺序（决策快照）

> 本节记录用户 2026-12-16 对前序欠账的拍板；逐条覆盖状态见各行与验收记录。本轮不改版本号；不 push 功能提交、不发布新版本（待用户明确确认后再定版本与发布）。

- **上证50 研究卡（A-01）**：补做**最小版**，不单独开旧 1.5.0 补丁，列为 **1.6.x 独立批次**：只读个股研究卡（先 50 只名单）、5 类行业模板（银行/保险/券商/周期/消费）、手工/CSV 财报（复用 research/schema v3，现有自动财报抓取仅可选辅助）、质量/估值/风险/缺口卡；不接 Tushare/付费源（另行许可申请）、不评分、不买卖信号。先出小规格、工作量拆解与提交顺序，**待用户确认后再实现**。状态仍开放（未实现）。
- **明确不做（并记录理由）**：上传（A-22）、SSE 热刷新（A-23）从 §3 顺延队列移除（本地工具优先手动刷新，上传涉及隐私/服务端与明确需求缺失）；可选/通用官方文件采集器（A-21）不做（只保留已接入定向固定来源，不做通用爬虫）；ECharts 5.5.1（B-36）冻结、不主动升级（安全公告或明确特性需求再立项）。
- **保留待办**：术语表与新手解释（A-04）保留、纳入下一批文档/UI 小修；复盘提醒（A-06）保留、低优先、不划不做。
- **浏览模式研报按钮（B-30）口径已定**：依赖本机文件/OCR/研报写盘的按钮在 serve/demo 统一禁用并标「仅桌面版」（与 dispatch unsupported 一致），Tauri 全可用；纳入下一批低风险 UI 小修并补文案/契约测试。状态由「无法确认」改为「仍开放」（待实施）。
- **旧更新入口不追溯**：1.2.15 App 内旧入口（C-03）、1.3.3 旧更新 UI（C-04）、1.4.0.8 旧版安装版/桌面壳冒烟（B-15）标记明确不做、不追溯；改为只验**当前 1.5.2+** 的 `/S`、`/UPDATEVIEW`、跨版本原位升级、卸载、回滚/降级（B-09、C-01 等保持开放并按 VM 矩阵复测）。
- **本机可做数据正确性补测（立即优先）**：真实 `--serve` 双实例同 data-dir 锁/连接上限/慢头超时/CSP 实际响应/拒绝未受检保存；5/4 元缓存双入口回放；旧 Pack 无冲突标记加载与国债降级；供应商一侧失败/回退注入；ERP 时效/评估截止/交易日历交叉校验。每项先写可失败测试/脚本 → 修复或确认已修 → 独立提交 → 门禁 + 验收记录。对应行：B-01/B-02、C-16 等已部分覆盖，B-03/B-04/B-05/B-06/B-07、C-05/C-06、B-29、B-16 等按此推进；B-17（重复证券末行覆盖）等产品语义另需决策。
- **桌面 E2E（第 2 步）**：在当前 1.5.2 交互桌面做一轮启动/托盘/单实例/窗口状态、原生选择器+导入落盘、真实 OCR、16:10 计划任务与报告、IME/剪贴板、更新弹层；可用 Computer Use 或手动，如实记录（B-10/B-11/B-12/B-13、C-07..C-09、C-14、C-17..C-19、C-21/C-22 等）。
- **隔离 VM 矩阵（最高风险，必须安排）**：真实 `/S`、`/UPDATEVIEW`、跨版本原位升级（1.5.0.2/1.5.1→1.5.2→后续）、真实卸载、失败回滚/降级、v3 迁移备份与恢复、第二 Windows 用户、125%/150% DPI、非 UTC+8。先出可照做复测步骤清单与判定标准；由用户授权/执行，不改真实用户数据。状态保持开放（B-09、C-01、B-14、C-09、D-02）。
- **真实联网全量 300 股广度、实时供应商故障**：保持 NOT_RUN，另在授权网络窗口做。
- **recover/qoder-floating-ui（D-01）**：安排一次只读评审（11 个提交 vs 当前 main 的冲突、与宋刻账簿/证据账簿/T3 渲染边界/无框架原则兼容性、可摘取样式或交互改进）；倾向评审后归档/关闭、不合并大改，仅将仍适用点另做小提交；评审结论先报用户确认。
- **Authenticode 签名/SmartScreen（D-03）**：维持明确不做（Ed25519 清单签名 + SHA-256 + UPDATE_SIGNING.md；手动下载可能提示未知发布者已接受）；不列欠账。


## 2026-12-16 本机补测执行进度（本轮）

- 已完成并改为已覆盖：**B-02**（真实 --serve 连接上限/慢头超时）、**B-05**（旧 manifest 无标记磁盘加载与国债降级 fixture）、**B-30**（浏览模式研报按钮口径小修，契约/静态测试）。统计重算：**92 行：已覆盖 32 / 仍开放 51 / 明确不做 9 / 无法确认 0**（B 38: 20/16/2/0）。
- 本轮全量门禁 `scripts/test.ps1 -Smoke`：TEST_OK（Rust 536 passed/1 ignored + helper 6 passed；Node 197 passed；增强真实进程冒烟全部通过）。
- 本轮未完成、保持开放/NOT_RUN：B-04（盘前/盘中真时间入口）、B-06/B-07（ERP/评估截止真实或存档数据入口）、B-29（日历 vs 生产 K 线交叉校验）、C-05（受控代理/上游真实故障注入）、C-06（5/4 元短长缓存夹具驱动桌面与 --report 双入口）、B-17（产品语义待拍板）；Step2 真实桌面壳 E2E 未执行；隔离 VM 清单只交付未执行；真实 300 股联网广度/实时供应商故障保持 NOT_RUN；D-01 只读评审未执行。
- 证据与复现命令见 `docs/acceptance/shisui/backlog-local-verification-2026-12-16/report.md`；本地提交 `6274992`、`81fb0ec`/`2239de6`、`4803ee1`（不 push）。

## 引用缩写

- `PLAN` = `docs/PLAN.md`；`CH` = `CHANGELOG.md`。
- `acc152` = `docs/acceptance/shisui/1.5.2-2026-12-16/report.md`；`acc16` = `docs/acceptance/shisui/1.6.0-2026-12-16/report.md`。
- `s7-s9` = `docs/acceptance/shisui/s7-s9-remediation/report.md`；`audit-12-11` = `docs/acceptance/shisui/audit-remediation-2026-12-11/report.md`。
- `native` = `docs/acceptance/shisui/native-update-chain-2026-12-16/report.md`；`render` = `docs/acceptance/shisui/render-boundary-2026-12-16/report.md`；`repair` = `docs/acceptance/shisui/repair-batch-2026-12-16/report.md`。
- `attNN` = `docs/acceptance/shisui/attempt-NN/report.md`；`ui1/ui2/ui3` = `docs/acceptance/shisui/ui-evidence-ledger/batch1-report.md`、`batch2-report.md`、`batch3-report.md`。
- 其余 `file:line`/提交哈希为仓库相对路径或 git 可查对象；`report.md` 行号均指历史报告现有原文（账本不改旧报告）。

## 账本明细

| ID | 来源 | 事项 | 状态 | 证据（file:line / commit / 报告） | 建议（补做/决策/不做 + 环境） |
| --- | --- | --- | --- | --- | --- |
| A-01 | PLAN:227-231,292,501；acc152:28；git log | 1.5.0「上证50 研究卡」未交付（1.5.0 实际为投资内核 v2）。 | 仍开放 | 无 `000016` 个股研究卡代码/测试/验收；PLAN §7.2 仍为规划、§8:292 仍 `[ ]`；1.5.0 发布说明为 `4aaebf7` 投资内核 v2。 | 需用户拍板已拍板（2026-12-16）：补做最小版，不单独开旧 1.5.0 补丁，列为 1.6.x 独立批次；只读个股研究卡（先 50 只名单）、5 类行业模板（银行/保险/券商/周期/消费）、手工/CSV 财报（复用 research/schema v3，现有自动财报抓取仅可选辅助）、质量/估值/风险/缺口卡；不接 Tushare/付费源（另行许可申请）、不评分、不买卖信号。先出小规格、工作量拆解与提交顺序，待用户确认后再实现；本项仍开放（未实现）。 |
| A-02 | PLAN:225,282,290；docs/rules/market-review-rules.md:133 | 2.0 研究 spike：数据就绪矩阵、复权/总收益与月/周线口径、阈值/状态机、walk-forward 回测方案。 | 仍开放 | 仓库 `docs/` 无独立研究 spike 文档；仅罗盘代码/规则实验与 `market-review-rules.md:133` 将样本外验证列为第三阶段；PLAN §8:290 仍 `[ ]`。 | 先做文档/数据就绪矩阵与口径评审；本机可写文档，真实数据验证需网络/许可。 |
| A-03 | PLAN:225,291；att13:77；CH:105,217,247；cli.rs:144-166 | 1.4.0 罗盘回测报告与样本外真实数据口径未收口。 | 仍开放 | 已有 walk-forward 逻辑与三态报告桩（`--compass-walkforward`、`get_compass_walkforward_report`、`comparable` 样本外口径），CH:217 明确历史可得性写 `HISTORICAL_AVAILABILITY_UNVERIFIED` blocker；无真实样本外报告/验收，PLAN §8:291 仍 `[ ]`。 | 作为 P1 研究缺口：先冻结真实数据快照与口径并产出 walk-forward 报告；本机可做代码/回放，真实数据需授权/网络。 |
| A-04 | PLAN:297 | 术语表与新手解释（PE 分位、ERP、MA200、折溢价、跟踪误差、风险预算）。 | 仍开放 | 全仓文档无术语表/glossary；PLAN §8:297 仍 `[ ]`；仅零散口径注释。 | 保留待办（2026-12-16 用户拍板），纳入下一批文档/UI 小修；本项仍开放。 |
| A-05 | PLAN:298；CH:246 | 决策日志导出 JSON 能力。 | 已覆盖 | CH:246（1.4.0）记录「localStorage 保存/清空/导出 JSON」；`src/app.js:6601-6613` 生成 `shisui-compass-decision-log.json` 并提示未保存修改不导出。 | 已交付；建议用户确认后单独勾掉子项（不改本次 PLAN §8 勾选）。 |
| A-06 | PLAN:298 | 决策日志「复盘提醒」能力。 | 仍开放 | `src/app.js:6165` 仅有复盘日期输入 `reviewDate`，无提醒/通知/到期检查代码或验收；PLAN §8:298 未拆项。 | 保留待办、低优先、不划不做（2026-12-16 用户拍板）；本项仍开放。 |
| A-07 | PLAN:299；CH:248；src/app.js:5820-5837,6434,6750 | 数据健康页与 pack 状态在罗盘页可见（1.3.15/1.4.0 契约）。 | 已覆盖 | `src/app.js:5820-5837` 罗盘健康条展示数据模式、Pack 状态/失败/未初始化与 as_of，`:6434` 挂载，`:6750` 设置页数据健康；`tests/research-model.test.js:354-410` 覆盖 packStatusView/dataModeLabel；CH:248（1.4.0）记录健康条上线。 | 主项已覆盖，建议用户确认后在 §8 单独勾掉；完整 P2 矩阵（conflict/raw/quality）仍见 A-14。 |
| A-08 | PLAN:106,133,148；CH:68；source_registry.rs:185-198,618-620 | 数据层 P2：ChinaBond 10Y 官方访问（官方源/许可/回退）。 | 仍开放 | CH:68 明确移除未实现的 `chinabond` 10Y 备源占位；`sources_for(Bond10)` 仅 `eastmoney`（`source_registry.rs:618-620`），无 chinabond 代码。 | 仍开放；需先 spike 官方访问方式/许可，本机需网络；若拿不到则明确降级为东财单源并记录。 |
| A-09 | PLAN:107,128；kline.rs:279-360,379；CH:68,267；source_registry.rs:166-171 | 数据层 P2：国证指数 CNI（399006/399673）官方覆盖。 | 仍开放 | `cnindex` 日线适配器已实现并注册（`kline.rs:279-345`、`source_registry.rs:166-171`），但 `routed_kline_uncached` 仅 399006 在 新浪/腾讯 后尝试 cnindex（`kline.rs:358-362`），399673 未走 cnindex；PE/PB/股息 cnindex 占位已在 CH:68 移除。 | 部分覆盖（399006 备用日线）；399673 官方覆盖/399006 主源与 fixture 待补。需网络/官方条款确认，本机可开发 fixture。 |
| A-10 | PLAN:108,132；source_registry.rs:208-221 | 数据层 P2：基金公司净值覆盖 2–3 家持仓 ETF 管理人。 | 仍开放 | 注册表只有 `eastmoney_fund`/`tiantian`（`source_registry.rs:208-221` 及 `sources_for(EtfNav)` 测试）；无基金公司官网 adapter/fixture；PLAN §2.4 未收口。 | 仍开放；需逐家许可与页面 fixture；本机需网络/许可，不可做通用爬虫。 |
| A-11 | PLAN:105；hs300.rs:987,993；acc16 §4.2 | 数据层 P2：深交所 ETF 列表/官方份额（SZSE）。 | 仍开放 | `hs300.rs:987,993` 显式 `szse_status="missing"` / `SSE_ONLY_CONFIRMED_SOURCE_SZSE_UNAVAILABLE`；注册表无 SZSE 源；1.6.0 验收 §4.2 保持缺失。 | 仍开放；需 SZSE 官方页面/接口 spike 与许可；当前 1.5.2 已诚实保持 missing，需用户决定是否排期。 |
| A-12 | PLAN:112,115,148；CH:70-85；source_registry.rs:129-263,557-625；acc152 §4.2 | 数据层 P2：≥2 官方源、fixture/失败回退的基础路由与降级链路。 | 已覆盖 | `source_registry.rs:129-263` 注册 CSIndex/SSE/CNINFO 等官方源，`source_router_failover_and_circuit_breaker_and_sqlite_degradation`、`circuit_breaker_is_scoped_per_dataset` 测试；CH:70-85（1.5.0/1.5.0.1）记录 SQLite 增量底座、SourceRouter 熔断与降级；隔离 live：CSIndex/SSE/CNINFO 见 acc152 §4.2。 | 基础能力已覆盖；但统一 reconcile 与 §2.8 正式签收见 A-13/A-15，不等同全部收口。 |
| A-13 | PLAN:116,142,149；§9.3:330 | 数据层 P2：多源 reconcile（同日同字段容差、冲突记录、不平均、优先级、UI 原因码）。 | 仍开放 | 全源检索无统一 `reconcile` 实现；仅有分域保护（CH:165 旧 Pack 冲突标记、CH:227 Pack Bond10 冲突整段不写入、`etf_metrics.rs:189` 同日净值 1e-9 容差/冲突拒绝、`data` 各原因码）；无跨官方源同日容差/冲突台账/UI 统一验收。 | 仍需定义统一 reconcile 契约或明确降级为各域规则并做验收；本机可做规则/测试，真实源需网络。 |
| A-14 | PLAN:117；src/app.js:6657-6750；CH:70-85 | 数据层 P2：完整数据健康页（按数据集/源最新日期、stale/conflict、raw 归档、pack 版本、质量失败）。 | 仍开放 | `src/app.js:6657-6750` 已有数据模式/逐来源/缺口/Pack 区；CH:70-85 记录逐数据集来源、本地最新日期、降级/熔断；但未找到 raw 归档、conflict 台账、质量失败在健康页的完整验收。 | 基础健康页/罗盘健康条已覆盖（A-07）；补全矩阵并定义可见性，本机可做。 |
| A-15 | PLAN:145-152；acc152:28 | 数据层 P2/P3 按 §2.8 的正式验收收口。 | 仍开放 | 无针对 §2.8 六条验收的完整报告/签收；acc152:28 仍将数据层 2.0 §2 P2/P3 列为未正式收口；1.5.2 验收只覆盖本次研究增量。 | 应先列数据就绪/验收矩阵、补 A-13/A-14/A-16/A-17/A-20，再签收；本机为主，真实源需网络。 |
| A-16 | PLAN:121；CH:5-36；acc152 | 数据层 P3：报告/证据快照引用 pack hash。 | 仍开放 | `report.rs`/`research.rs`/`research_cmd.rs` 检索无 `pack_id`/`pack_hash` 引用；`app.js:665/6673` 只在设置/健康显示 pack；证据快照无 pack hash 字段。 | 仍开放；需 schema 版本化加入 pack 版本/清单哈希（本地代码改动，另立任务）；在此之前不能虚构可追溯。 |
| A-17 | PLAN:122；cli.rs:144-166；acc152 §3.2 | 数据层 P3：定时增量 ETL 使用交易日历。 | 仍开放 | `cli.rs` 仅有显式 `--sync-research` 手动同步与单一 16:10 报告任务；无增量 ETL 调度/交易日历驱动队列；`trading_calendar`/缓存目标日测试只覆盖读取路径。 | 仍开放；需设计 opt-in 增量任务与日历/重试/水位；本机可设计/实现，若涉计划任务需用户确认。 |
| A-18 | PLAN:123；CH:5-36；acc152 §4.2 | 数据层 P3：ETF 份额/净流入（本次已交付的 SSE 510300 范围）。 | 已覆盖 | CH:5-36（1.5.2）交付 SSE 官方份额原始十进制字符串、`estimated_net_flow_cny` 仅最终份额/相邻交易日/当日净值/无拆分时估算并标注非官方；acc152 §4.2 隔离 live 510300 9 条；深市/其他基金见 A-11。 | 已按限定范围交付；请勿宣称全市场/全 ETF 份额或官方净流入；其余仍开放。 |
| A-19 | PLAN:123；CH:86-112；source_registry | 数据层 P3：基金持仓与宏观扩展。 | 仍开放 | 1.5.0 扩展了 Tier 1 宏观（10Y、两融、AH 溢价、PE 剪刀差等，见 CH:86-112）；未找到基金持仓/十大重仓/持有人数据表或 adapter；宏观 Tier 2 仍预留。 | 宏观 Tier 1 已覆盖但非全部扩展；基金持仓仍开放，需数据许可/网络与字段定义。 |
| A-20 | PLAN:123；trading_calendar.rs:51,81,111；acc152 | 数据层 P3：PIT 字段 published_at 的统一接入。 | 仍开放 | `trading_calendar.rs:51,81,111` 有 `published_at`/`generated_at` 校验；1.5.2 有财报版本与公告披露日/可观测截止 PIT；但宏观/ETF/日均未统一 `published_at`，历史可用性仍标 unverified。 | 按数据集列 PIT 口径与发布字段，优先研究域；本机可做契约/测试，真实历史源需许可。 |
| A-21 | PLAN:124 | 数据层 P4（可选）：官方公开文件采集器（只保留已接入固定来源，不做通用采集器）。 | 明确不做 | 现有 CSIndex `.xls`、SSE 份额、CNINFO 元数据为窄场景 fetcher；无独立官方文件采集器框架；PLAN:124 标可选，通用爬虫明确不做。 | 2026-12-16 用户拍板：明确不做，只保留已接入的定向固定来源（CSIndex/SSE/CNINFO 等）；不做通用爬虫。 |
| A-22 | PLAN:157 | §3 顺延：上传能力（用户数据/档案上传）。 | 明确不做 | 全仓无上传 endpoint/UI 能力（仅有本地文件导入/CSV/研报导入）；PLAN:157 仍列顺延。 | 2026-12-16 用户拍板：明确不做，从 §3 顺延队列移除；理由：本地工具优先手动刷新/导入，上传涉及隐私与服务端边界且无明确需求。若未来需上传另立需求评审。 |
| A-23 | PLAN:157 | §3 顺延：SSE 热刷新（Server-Sent Events 实时行情/状态推送）。 | 明确不做 | `src/`/`src-tauri/` 检索无 `EventSource`/`text/event-stream` 实现；PLAN:157 仍列顺延。 | 2026-12-16 用户拍板：明确不做，从 §3 顺延队列移除；理由：无授权实时行情源/本地研判优先手动刷新，不引入持续实时推送。若未来获得实时源另立项。 |
| A-24 | PLAN:157；ocr.rs；CH:681,701 | §3 顺延：OCR 能力落地。 | 已覆盖 | `core/ocr.rs` 解析/窗口识别、`main.rs:272-323` 预览读取与 `ocr_preview_tests`；CH:681/701 记录 OCR 预览待确认与负成本修复；已在桌面路径接线（真实 OCR 运行验证仍见 B-08）。 | 功能已落地；不要等同于真实 OCR 环境验收。 |
| A-25 | PLAN:157；Cargo.toml:13；main.rs:1602；CH:746；serve.rs | §3 顺延：桌面互斥（单实例）。 | 已覆盖 | `tauri-plugin-single-instance` 依赖 `Cargo.toml:13`、`main.rs:1602` 注册；CH:746 记录第二实例退出并唤起已有窗口；serve 侧另有跨进程 data-dir 锁测试。 | 桌面互斥已落地；真实桌面第二实例联测仍在 B-10/C-01 环境范围。 |
| A-26 | PLAN:218-225,291；CH:244-256 | 1.4.0 ETF 罗盘主体（四问/情景/触发/反事实/风险预算/代表性 ETF/证据缺口/日期/决策日志）。 | 已覆盖 | CH:244-256（1.4.0）记录罗盘页、六指数就绪矩阵、四问、决策日志（含导出）、代表性 ETF、三态 walk-forward 展示与健康条；`compass.rs`/`app.js` 与 tests 存在；UI 验收见 attempt-05/ui ledger 等历史记录。 | 主体已覆盖；其中真实数据/回测报告/样本外口径不因此关闭（A-03/B-06/B-07）。 |
| B-01 | PLAN §11.2:392；s7-s9:60,105；CH:162；smoke_release.ps1:166-290 | P1-01（真实 --serve 进程子集）：同 data-dir 第二实例拒绝、CSP/X-Frame-Options、401/403、拒绝未受检 save_holdings、持仓 CAS。 | 已覆盖 | `scripts/smoke_release.ps1:166-290` 启动真实 release `--serve`，验证 `SERVE_DATA_DIR_IN_USE_OK`、`SERVE_SECURITY_HEADERS_OK`、`SERVE_UNAUTHORIZED_401_OK`、`SERVE_FORBIDDEN_ORIGIN_403_OK`、`SERVE_UNCHECKED_SAVE_REJECTED`、`SERVE_HOLDINGS_CAS_OK`；acc152 §2/§4.2 `SMOKE_OK`；acc16 §4.2 Edge 7/7 真实隔离 serve。 | 已覆盖此真实进程子集；连接上限/头超时（B-02）现已由 2026-12-16 本机补测的真实 TCP 探针覆盖（`SERVE_REAL_CONNECTION_CAP_OK`、`SERVE_REAL_HEADER_TIMEOUT_OK elapsed=10.0s`）；不要以单测替代真实进程。 |
| B-02 | PLAN:392；s7-s9:45,105；CH:162 | P1-01 残余：真实 --serve 的连接数上限与请求头超时外部入口。 | 已覆盖 | `scripts/smoke_release.ps1` 新增原始 TCP 探针（2026-12-16）：72 个空闲连接压住 64 上限后第 65+ 连接立即 EOF 无响应；半截请求头约 10s 关闭。真实 1.5.2 release 与全量 `test.ps1 -Smoke` 输出 `SERVE_REAL_CONNECTION_CAP_OK`、`SERVE_REAL_HEADER_TIMEOUT_OK elapsed=10.0s`、`SMOKE_OK`、`TEST_OK`；证据 `docs/acceptance/shisui/backlog-local-verification-2026-12-16/report.md` §1.1；本地提交 `6274992`。 | 已覆盖真实 `--serve` 进程连接上限与慢请求头超时；本项无需生产代码修复（确认已实现）。 |
| B-03 | PLAN:393；s7-s9:61；CH:163 | P1-02：pick_image 引用保留的当前批次原图不被连续失败批次淘汰（真实原生选择器入口）。 | 仍开放 | s7-s9:46/61 记录 `ocr_preview_tests::keep_reference_survives_newer_batches` 等单元测试；CH:163（1.4.0.8）声明修复；但真实原生选择器失败/旧批次晚回未验证。 | 代码+单测已覆盖；需桌面壳/受控原生对话框失败注入测试，本机桌面可做。 |
| B-04 | PLAN:394；s7-s9:62；CH:164 | P1-05：盘前/盘中缓存命中按目标日校验、重抓与重试窗口（真实入口）。 | 仍开放 | s7-s9:47 记录 `kline_chain_truncates_rows_after_target_and_is_not_lagging`、`short_primary_does_not_block_longer_fallback`、`validated_cache_refetches_when_cached_value_is_rejected`、`rejected_cache_within_retry_window_is_served_stale_without_refetch`；CH:164 修缓存 30 天；真实盘前/盘中时间入口未跑。 | 本机可补：隔离数据目录+可控时钟/预置缓存夹具，走真实取数入口；覆盖重抓/重试窗口。 |
| B-05 | PLAN:395；s7-s9:63；CH:165,227-228 | P1-06：旧 Pack（manifest 无冲突检测标记）实际加载与国债降级。 | 已覆盖 | 新测试 `legacy_pack_without_conflict_marker_loads_and_bond_degrades`（`core::data::cache_tests`，本地提交 `81fb0ec`/clippy 修正 `2239de6`）：从磁盘删掉 Bond10 manifest 的 `conflict_checked` 字段、重写 manifest 与 current.json SHA-256，再 `pack::load_current` 重新加载，断言标记 None 且 `pack_bond` None。`cargo test ... legacy_pack...` → 1 passed；全量 gate 通过。见 `docs/acceptance/shisui/backlog-local-verification-2026-12-16/report.md` §1.2。 | 已覆盖旧 schema 形态的真实磁盘 manifest 加载与国债降级（fixture 由新 Pack 移除标记模拟，不是从历史发行包回收的旧文件）；旧 Pack 可用新 build fixture 复现，不宣称历史旧包实机回收。 |
| B-06 | PLAN:396；s7-s9:64；CH:166 | P1-07：罗盘对真实数据的 ERP 时效/共同日与 PE/股息/国债域校验。 | 仍开放 | s7-s9:48 测试 `erp_requires_a_recent_common_date`、`out_of_range_pe_and_dividend_are_rejected`；CH:166（1.4.0.8）修 ERP 7 日与域校验；无真实数据入口验收。 | 需真实/存档数据快照回放（隔离 data-dir，只读）；本机可做夹具，真实源需网络/许可。 |
| B-07 | PLAN:397；s7-s9:65；CH:166,217 | P1-09：罗盘独立评估截止与历史未覆盖阻断（真实入口）。 | 仍开放 | s7-s9:48 测试 `assessment_uses_independent_eval_cutoff_and_blocks_incomplete_history`、`complete_history_has_no_incomplete_blocker`；CH:217 新增 `HISTORICAL_AVAILABILITY_UNVERIFIED`；真实历史可得性未验证。 | 需先获可靠历史 PIT 发布时间数据，再做真实数据评估/阻断验收；本机仅能做 fixture/文档。 |
| B-08 | s7-s9:106；ui2:166；ui3:222；s7-s9:46 | 真实 OCR：截图/逐行复核/重置，以及连续失败批次原图保留。 | 仍开放 | s7-s9:46 仅 `ocr_preview_tests` 单测；ui2:166、ui3:222 明确真实 OCR 路径 NOT_RUN；无后续真实 OCR 验收。 | 桌面本机可用真实截图（脱敏测试图）跑 OCR 连续失败/复核/重置；需本机桌面壳与 OCR 引擎。 |
| B-09 | native:141-146；s7-s9:110-111；PLAN §3:156-158；acc152 用户实测补记 | 真实 NSIS 安装剩余矩阵：`/S` 静默安装/升级、真实卸载、冲突/跨目录/原位细节、任务 XML 迁移、失败回滚/真实降级演练、逐步窗口/注册表/快捷方式证据。 | 仍开放 | native:141-146 与 s7-s9:110-111 明列未跑；用户实测已覆盖本次应用内 1.5.1→1.5.2 原生 update-agent + `/UPDATEVIEW`（见 C-16）；但无更新窗口逐步截图，`/S` 静默、卸载、失败回滚/真实降级、第二用户等仍 NOT_RUN；attempt-11:122,155-164 仅一次 1.2.15→1.2.30 `/S` PASS，不代替完整矩阵。 | 2026-12-16 用户拍板：旧版本入口不追溯，只验当前 1.5.2+ 的 /S、/UPDATEVIEW、跨版本原位升级（1.5.0.2/1.5.1→1.5.2→后续）、真实卸载、失败回滚/降级、v3 迁移备份恢复；先出隔离 VM 复测步骤清单与判定标准，由用户授权/执行。高优先剩余项；需隔离 Windows VM/测试用户 + 旧版安装包。 |
| B-10 | render §6:120-125；ui1:168；ui2:164；ui3:216；acc152 §3/§5；acc16 §3 | 真实 Tauri/WebView2 桌面窗口、原生 chrome/tray/fullscreen、真实 WebView2 渲染。 | 仍开放 | render §6:120-125；ui1:168；ui2:164；ui3:216；acc152 §3；acc16 §3 均列 NOT_RUN；目前只有 Edge headless/CDP 与 `file://` demo、隔离 `--serve` 证据。2026-12-16 用户实测仅覆盖一次真实应用内升级路径（C-16），不等同 Tauri 窗口/托盘/全屏/IME/DPI 验收。 | 需真实桌面会话（本机或测试机）做 E2E/截图/交互；不能以 Edge headless 或单次升级替代。 |
| B-11 | s7-s9:111；ui1:165；ui2:163,169；ui3:215,223 | 真实文件导入：原生 OS 文件选择器、持仓文件/研报导入、实际合并写盘。 | 仍开放 | ui1:165、ui2:163、ui3:215 原生对话框 NOT_RUN（只 CDP `DOM.setFileInputFiles`）；ui2:169、ui3:223 导入实际 merge 写盘 NOT_RUN；s7-s9:111 真实文件导入 NOT_RUN。 | 桌面本机：用真实选择器导入脱敏文件到隔离 data-dir，再验证 merge 落盘/CAS；原生对话框可用受控自动化或人工。 |
| B-12 | s7-s9:111；ui2:167；ui3:218；acc152 §3 | 真实计划任务：开关/创建/迁移、16:10 触发、reveal_report/打开报告目录。 | 仍开放 | ui2:167、ui3:218 真实 Windows 计划任务/报告 reveal NOT_RUN；acc152 §3 真实 16:10 任务运行 NOT_RUN；仅有安装器自检与静态/模拟证据。 | 需隔离 Windows 测试用户/VM，检查任务 XML、启停/触发器、目标日执行与报告目录；不要在真实用户任务上试验。 |
| B-13 | s7-s9:111；acc152 §3；acc16 §4.3 | 真实 `--report`/应用内日报生成（含数据失败降级与报告落盘/展示）。 | 仍开放 | acc152 §3 将真实 `--report` 调度/运行列 NOT_RUN；真实报告生成在 s7-s9:111 与 ui2:167 NOT_RUN；现有为 `report.rs` 单测/隔离报告段验证/发布 smoke 未执行真实日报。 | 本机隔离 data-dir 可用本地夹具/受控数据跑真实 `--report`；若需在线数据则需网络。 |
| B-14 | s7-s9:112；PLAN §11.2 | 非 UTC+8 机器上的日期语义（交易日、报告日、as_of）。 | 仍开放 | s7-s9:112 明列非 UTC+8 主机 NOT_RUN；代码单测固定北京时间（CH:164），本机为 UTC+8；无其他时区实机验收。 | 需 Windows 时区设为非 UTC+8 的测试 VM/用户会话；本机可改时区但影响用户环境，建议隔离 VM。 |
| B-15 | s7-s9:113 | 1.4.0.8 安装版/桌面壳冒烟（历史版本）。 | 明确不做 | s7-s9:113 明列 NOT_RUN；1.4.0.8 已被 1.4.0.9–1.5.2 取代，无后续补测记录。 | 2026-12-16 用户拍板：旧 1.4.0.8 安装版/桌面壳冒烟不追溯；只验当前 1.5.2+ 的桌面壳与安装矩阵（B-10、B-09、C-01 等），历史版本不再单独补测。 |
| B-16 | s7-s9:67-85 | s7-s9 复检修复其他真实入口项：SSRF IPv4/NAT64、OCR TOCTOU、缓存 30 天清理、更新助手独占、前端 URL 白名单/转义、提交队列 recompute、normHolding、技术观察口径、日历未覆盖年份、卸载四段 DisplayVersion、罗盘 blocker 中文标签。 | 仍开放 | s7-s9:67-85 列为「真实入口 NOT_RUN」；后续 CH:162-169/1.4.0.11 有代码与单测/静态覆盖；未见这些项的真实桌面/网络入口验收。 | 按风险分批在桌面/隔离网络补测；单测与代码修复已覆盖逻辑，不要标为真实入口已验。 |
| B-17 | PLAN §9.3:330；PLAN §10.3:364 | 同批导入/OCR 预览出现重复证券代码时末行覆盖前行的数据丢失风险。 | 仍开放 | `tests/holdings-model.test.js:187-197` 仍明确测试「repeated new code as an update」后行覆盖（name=第二次）；`src/holdings-model.js:100-123` 以 `existing = findIndex` 后替换；`CH` 无对应修复记录。 | 旧问题仍在当前语义中；需用户定义（拒绝整批/合并数量成本/提示人工确认）再改，本机可做。 |
| B-18 | PLAN §9.3:330；PLAN §10.3:364；CH:162-164,263-270 | 行情来源、回退与报价日期标签（不把缓存/降级冒充在线）。 | 已覆盖 | CH:162-164（1.4.0.8）修来源/目标日缓存；CH:263-270（1.3.15）建立 SourceStatus/数据源注册；CH:62（1.5.0.2）补 SQLite 降级 `DataOrigin::Sqlite`/stale；`source_registry.rs` 与 `data` 测试覆盖。 | 已覆盖代码/单测/发布记录；真实网络/异常入口仍见 C-05/C-15b。 |
| B-19 | PLAN §9.3:330；PLAN §10.3:364；raw_archive.rs:19-28,96-127,166-203；commit 741281c | raw 归档的请求级元数据与 bin/meta 成对可见性（原子写入/修复/并发）。 | 已覆盖 | `raw_archive.rs:19-28` 元数据含 source/dataset/url/content_type/fetched_at/bytes/sha256；`:96-127` 同目录临时文件+sync+rename，`:127-160` 修复不完整/不匹配对；测试 `repairs_bin_only_and_writes_meta`、`repairs_corrupt_bin_without_leaving_temps`、`repairs_mismatched_meta`、`concurrent_same_content_leaves_single_complete_pair`；提交 `741281c`（P1.2.1）、`89c1c05` 日历加固。 | 已覆盖；建议保留归档测试作为回归；注意归档不存请求头/Key 的边界已写入注释。 |
| B-20 | PLAN §9.3:330；PLAN §10.3:364；CH:131,168,679,681；holdings_import.rs:849 | 日报与界面成本口径（成本价/成本金额、负摊薄、缺失不伪 0）。 | 已覆盖 | CH:131（1.4.0.11）修负摊薄成本；CH:168 缺失成本不伪 0；CH:679/681 区分成本价/成本金额、OCR 待确认不猜；`holdings_import.rs:849` 起 `preserves_leading_zero_and_negative_cost` 测试。 | 已覆盖；若需对真实券商导出样本再验收可另列真实文件导入 B-11。 |
| B-21 | PLAN §9.3:330；PLAN §10.3:364；acc152 §1/§4.2；CH:5-36 | 财报口径与更正/多披露版本（含更正版本模型）。 | 已覆盖 | 1.5.2 引入 schema v3 `stock_financials_versions`，按 `disclosed_at<=knowledge_cutoff` 取已知最大版本、迁移备份/回滚、`PIT_PARTIAL_RESTATEMENTS_BEFORE_V3`；acc152 §4.2 演练及 CH:5-36；单测见 acc16 §3.1/验收记录。 | 模型层已覆盖；真实公告与财报逐项对照、真实更正案例仍见 C-11。 |
| B-22 | PLAN §9.3:330；PLAN §10.3:364；CH:188-190；research.rs:1349-1390 | 研报模板范围与校验（scope 与证据快照一致，全部文本字段纳入禁用表述校验）。 | 已覆盖 | CH:188-190（1.4.0.6）记录统一校验入口、scope 合法值/快照一致、标题/范围/矛盾/免责声明等全字段；`research.rs:1349` `validation_scans_every_markdown_text_field`、`:1375` `validation_checks_scope_against_snapshot`、`:1320-1348` 幂等/混合引用测试。 | 已覆盖；真实保存/导出落盘失败仍见 B-38，真实桌面入口见 B-10/C-18。 |
| B-23 | PLAN §9.3:330；PLAN §10.3:364；etf_metrics.rs:25-26,527,852；CH:77 | ETF 跟踪偏差/误差窗口时效与口径（60 个共同交易日、样本/日期/分红限制）。 | 已覆盖 | `etf_metrics.rs:25-26,527` 固定 60 个共同交易日；测试 `tracking_difference_and_error_over_common_window`、`tracking_error_requires_min_samples`、`tracking_error_requires_no_big_date_gap`、`tracking_weekly_sampling_stops_pseudo_daily_error`、`tracking_dividend_window_stops_annualized_error`、`tracking_insufficient_common_days`；CH:77/581 记录口径/分红注释与实验参数。 | 已覆盖模型与单测；真实在线净值/价格入口另见 C-15b/B-06。 |
| B-24 | PLAN §9.3:330；PLAN §10.3:364；CH:178；tests/research-model.test.js:951 | AI 外发告知（用户明确知道外发字段范围）。 | 已覆盖 | CH:178（1.4.0.7）记录研报工作台/AI 解读卡/弹窗统一显示具体外发范围（快照/共享报价/技术观察/财报字段，不含成本/份额/报表原文件）；`tests/research-model.test.js:951` `aiOutboundNote states the full outbound scope and the local-only report`。 | 已覆盖；真实 AI 请求/受控回包仍见 C-10。 |
| B-25 | PLAN §9.3:330；PLAN §10.3:364；CH:178；commit a67ad73；s7-s9:51 | AI 实际连接目标校验与 HTTPS（SSRF/重定向/内网拒绝/Key 仅 HTTPS）。 | 已覆盖 | CH:178 记录 SafeResolver 拒绝本机/内网/保留地址、关闭自动重定向、仅同源重新校验、携 Key 强制 HTTPS；`a67ad73 fix(ai): validate resolved hosts, redirects and HTTPS key transport`；s7-s9:51 记录 NAT64/IPv4 兼容与 NAT64 测试。 | 工程与测试已覆盖；真实 AI 连接失败/受控回包另见 C-10。 |
| B-26 | PLAN §9.3:330；PLAN §10.3:364；CH:38-50；acc152 §4.3；native:112 | 更新安装绑定已校验哈希与冻结版本（不可替换安装包）。 | 已覆盖 | CH:38-50（1.5.1）原生 `shisui-setup-helper.exe update-agent` 独占暂存、副本字节重算 SHA-256、只读共享锁、冻结版本、`/UPDATEVIEW` 后版本回读；acc152 §4.3 本地更新源签名独立验证；native §6 门禁。 | 工程/发布链已覆盖；真实安装器 /S、/UPDATEVIEW 逐步与重启回读仍见 B-09/C-16。 |
| B-27 | PLAN §9.3:330；CH:181；acc152 §2/§4.2 | CI 安装器自检、锁依赖（`--locked`）、构建/发布链测试与 smoke。 | 已覆盖 | CH:181 记录 release build/metadata 加 `--locked`、CI 增安装器自检、locked 构建与运行入口 smoke，新增 `scripts/smoke_release.ps1`；acc152 §2/§4.2 `TEST_OK/SMOKE_OK`、7 installer selftest、CI 49804402120/49807384957 success。 | 工程链已覆盖；真实 Windows 安装/升级矩阵仍见 B-09/C-01，不可混淆。 |
| B-28 | PLAN §9.3:331；CH:164；s7-s9:47 | 日历年度覆盖：未覆盖年份不得把周末当目标日。 | 已覆盖 | CH:164（1.4.0.8）记录「日历未覆盖年份不再把周末当目标日」；s7-s9:47 测试 `target_day_skips_weekends_when_the_calendar_does_not_cover_the_year`；`trading_calendar.rs` 校验 published/generated 日期。 | 已覆盖此子项；生产 K 线与日历交叉校验仍见 B-29。 |
| B-29 | PLAN §9.3:331；PLAN §10.3:364 | 日历年度覆盖与生产 K 线交叉校验（生产数据与交易所日历不矛盾）。 | 仍开放 | 检索未发现「日历 vs 生产 K 线」交叉校验实现/测试/验收；现有测试只验证目标日跳过周末/日历未覆盖年份（B-28）；无日历与各指数日线缺口/错日对照记录。 | 仍开放；本机可做：对生产 K 线/交易日历差异输出原因码与缺失，不伪造；建议数据层收口时纳入 A-15。 |
| B-30 | PLAN §9.3:331；src/app.js:3315,3376；tests/render-boundary.test.js | 浏览模式/网页预览下研报按钮能力契约（生成/保存/导出哪些可用/禁用提示）。 | 已覆盖 | 本地提交 `4803ee1`：`research-model.js` 的 `researchActionPolicy` + `app.js` 8 个研报按钮统一 `aria-disabled`/`data-desktop-only`/标题「仅桌面版」/可见后缀与点击守卫，`setBusyButton` 保留禁用态；8 命令与 `commands.rs` serve unsupported 一致。`node --test tests\research-model.test.js tests\render-boundary.test.js` → 51 passed；全量 gate 通过（Node 197 passed / 0 failed）。见 `docs/acceptance/shisui/backlog-local-verification-2026-12-16/report.md` §1.3。 | 已按 2026-12-16 口径实现：serve/demo 的 build/generate/save/export/import/parse/save financial/evidence pack 按钮禁用并标「仅桌面版」，Tauri 全可用；`fetch_stock_financials` 不属本机文件/写盘清单（serve dispatch 可用，demo 原 unsupported 保留）。限定：模型/静态契约通过，尚无真实浏览器截图。 |
| B-31 | PLAN §9.3:331；PLAN §10.3:364；render §4.2/§5；CH:55-68 | AI 草稿/保存竞态与后台刷新覆盖编辑区（含 AI 草稿真正回滚）。 | 已覆盖 | render 验收 §4.2/§5 记录 `discardAiDraft`/`canRedrawEditor` 与动态回归；CH:55-68（1.5.0.2）记录确认放弃恢复已保存值、修移除 `renderAiPackagePanel` 无条件清标志；`tests/view-guard.test.js`/`render-boundary.test.js` 覆盖。 | 已覆盖；真实桌面冷启动 IPC 延迟仍见 C-08。 |
| B-32 | PLAN §9.3:331；CH:177；commit 6027d65；s7-s9:72 | serve Windows 用户/登录会话绑定实现（代码与单测层）。 | 已覆盖 | CH:177（1.4.0.7）记录 API 绑定当前 Windows 用户/登录会话（TCP 所有者 PID→SID/session），其他用户持 token 也拒绝；提交 `6027d65 fix(serve): bind API access to the current Windows user and session`；有 serve 用户/会话测试。 | 代码/单测层覆盖；真实第二 Windows 用户/共享主机行为见 D-02。 |
| B-33 | PLAN §9.3:332；PLAN §10.3:365；signals.rs:167,190,519；CH:82 | P3：均线/技术观察等值时的中性文案（不把持平说成多头/空头）。 | 已覆盖 | `signals.rs:167` MA20 等值、`:190` MA20==MA60 走等值分支，`:519` 测试「ma20 == ma60 应为中性」；CH:82（1.5.0）记录 MA200 持平时显示「持平 MA200」；CH:606 技术指标改技术观察中性描述。 | 已覆盖；可保留作为文案回归测试。 |
| B-34 | PLAN §9.3:332；PLAN §10.3:365；CH:363；quota.rs:129,581；src/app.js:5511-5524 | P3：Copilot 无限/已用完文案与额度状态说明。 | 已覆盖 | CH:363（1.3.13.3）记录额度已用完/暂无数据明确状态，不再显示读取失败；`quota.rs:129` 设「已用完」、`:581` 无限额度文案「无限」；`app.js:5511-5524` 映射 used_up 文案。 | 已覆盖文案/状态；真实 Copilot 账号网络查询另属真实 AI/额度请求未测（C-10 类似）。 |
| B-35 | PLAN §9.3:332；PLAN §10.3:365；CH:407,132；tests/view-guard.test.js:979-1003 | P3：模型选择器键盘操作与读屏/ARIA 契约。 | 仍开放 | 键盘/ARIA 已实现并测试：CH:407（1.3.12.4）搜索/↑↓/Enter/Esc，CH:132（1.4.0.11）无障碍契约，`view-guard.test.js:979-1003`（ARIA、focusout、Esc、combobox 语义）；但真实屏幕阅读器（Narrator/NVDA）播报未实测、无验收。 | 键盘/ARIA 可视为已覆盖；真实读屏器需桌面本机补测（Narrator 可用），用户决定是否列验收。 |
| B-36 | PLAN §9.3:332；PLAN §10.3:365；CH:138,570；PLAN:332 | P3：ECharts 5.5.1 依赖版本维护（CVE/升级策略）。 | 明确不做 | CH:570 记录随包 ECharts 5.5.1 / zrender 5.6.0 许可与 SHA256 核验，CH:138 主题更新；无自动升级/CVE 监控/长期维护策略或补丁记录；PLAN §10.3:365 明列 P3。 | 2026-12-16 用户拍板：冻结 ECharts 5.5.1，不主动升级；安全公告或明确特性需求再立项；保留现有许可核验。 |
| B-37 | PLAN §10.3:364；CH:227-228,165 | P2：Pack 回滚、离线回读与更新倒退保护。 | 已覆盖 | CH:227-228（1.4.0.2）Pack 装配合规检测 Bond10 冲突整段不写、离线回读拒绝冲突、回滚从历史包选最新完整包（不依赖当前指针/当前 JSONL）；CH:165 旧包冲突标记；1.5.2 TS5 pack 导入测试。 | 已覆盖 Pack 回滚/离线读/冲突；真实安装升级的版本倒退演练仍属 B-09/C-01。 |
| B-38 | PLAN §10.3:364；research_cmd.rs:222-228,292-295 | P2：研报/证据保存、导出、落盘失败处理与测试。 | 仍开放 | `research_cmd.rs:222-228,292-295` 对 `write_atomic` 错误映射为可读错误；`research.rs` 测试覆盖校验/快照，但未找到写入失败（只读目录/磁盘错误）注入测试或真实失败验收；旧 P2 列落盘失败。 | 本机可补：在隔离 data-dir 用只读目录/故障注入验证保存/导出不破坏旧文件并返回原因。 |
| C-01 | att08:137-148；att10:136-144；att11:120-129,166-174；att12:93；att13:74-75；att14:82；att15:75；att16:32-34；native:141-146；acc152 §5 | INSTALL_REAL 完整安装矩阵：跨目录/原位/静默升级、干净新装、真实卸载、冲突目录拒绝、任务 XML 迁移、载荷/卸载入口/退役/任务失败与撤销、完整旧版中断恢复。 | 仍开放 | attempt-08..16 全部 NOT_RUN；attempt-11 仅有 1.2.15→1.2.30 静默 `/S` 一次 PASS（att11:155-164）；native:141-146 仍列真实 `/S`、`/UPDATEVIEW`、卸载、回滚未跑；2026-12-16 用户实测只新增覆盖一次应用内 1.5.1→1.5.2（C-16），不关闭该完整矩阵。 | 2026-12-16 用户拍板：旧版本入口（1.2.15/1.3.3/1.4.0.8 等）不追溯；本矩阵只验当前 1.5.2+ 的 /S、/UPDATEVIEW、跨版本原位升级（1.5.0.2/1.5.1→1.5.2→后续）、真实卸载、失败回滚/降级、v3 备份恢复、任务 XML/注册表与需隔离 VM/第二用户项。先出可照做 VM 清单。 |
| C-02 | att11:155-164 | attempt-11 有界实测：本机 E:\Shisui 1.2.15→1.2.30 静默安装器 `/S` 升级 exit 0 与结果核验。 | 已覆盖 | att11:155-164 记录 `/S` exit 0、版本/哈希、卸载清单/快捷方式/任务/持仓哈希一致；明确是静默安装器，不是 App 内一键更新。 | 仅此有界用例已覆盖；保留为历史证据，不能外推完整 INSTALL_REAL（C-01）。 |
| C-03 | att11:140-153,166-170；att12:92；native §3 | 1.2.15 App 内一键更新曾 FAILED（旧助手 Get-FileHash 不可用）及历史入口复测。 | 明确不做 | att11:140-153 记录旧助手 `Get-FileHash` 不可用失败与日志；同报告改为 .NET SHA-256；att11:164/170 明确 1.2.30 之后一键链尚未验证；1.5.1 已改原生 helper 取代旧助手路径；原始 1.2.15 App 内入口未复测。 | 2026-12-16 用户拍板：旧更新入口（1.2.15 App 内旧链）不追溯；只验当前 1.5.2+ 的 /S、/UPDATEVIEW、跨版本原位升级/卸载/回滚；本行保留历史失败证据，不再作为待修补项。 |
| C-04 | att16:30-34；native:138-139；acc152 §4.3,§5 | attempt-16（1.3.3）未完成：真实点击安装/重启链路、受控 info/进度 vs 真实 check_update 弹层、隔离 VM 覆盖 1.2.30→1.3.3、1.3.2→1.3.3、失败回滚与任务保持。 | 明确不做 | att16:30-34 明列未完成与 UI_MOCK 受控数据；后来 1.5.1/1.5.2 改为原生 helper 并通过本地签名源验证（acc152 §4.3），但 1.3.3 旧 UI 路径未补测；native:138 仅用户报告更新无弹窗；2026-12-16 用户实测单次 1.5.1→1.5.2 见 C-16，不覆盖 1.3.3 旧 UI 路径或受控弹层。 | 2026-12-16 用户拍板：旧 1.3.3 更新 UI 路径不追溯；只验当前 1.5.2+ 的真实 /S、/UPDATEVIEW、跨版本原位升级/卸载/回滚与更新弹层；审核 Step2/VM 矩阵覆盖当前版本。 |
| C-05 | att08:142；att10:140；att11:126 | 反复 NOT_RUN：B2 真实供应商一侧失败/回退注入。 | 仍开放 | att08:142、att10:140、att11:126 明列真实供应商故障注入未做；当前有 SourceRouter failover/circuit breaker 单测（`source_router_failover_and_circuit_breaker_and_sqlite_degradation`）与 fixture 路由，非真实上游/代理故障注入。 | 本机可做受控代理/本地 fixture 返回错误、超时、坏包、半包，测主备切换/熔断/降级；需网络控制环境。 |
| C-06 | att08:74-76,141；att10:68-72,139；att11:65 | B3.2：构造短/长缓存（短序列末价 5 元、长序列末价 4 元）并驱动桌面与日报两个生产入口的离线回放。 | 仍开放 | att08:74-76/141、att10:68-72/139、att11:65 均明列 NOT_RUN；现有 `report_table_uses_shared_quote_and_never_tech_fallback`、`shared_quote_drives_market_value_500` 等函数级测试。 | 本机可做：隔离 APPDATA/data-dir 放 5/4 元夹具缓存，分别调用真实桌面取数命令与 `--report` 入口；不需要 VM。 |
| C-07 | att08:143；att10:141；att11:126；ui1:165；ui2:163；ui3:215 | A2：原生文件选择器竞态/长保存冻结与选择器返回后的当前工作面校验。 | 仍开放 | att08:143、att10:141、att11:126、ui1/2/3 原生选择器 NOT_RUN；后续 T3 修了忙态/焦点/AI 草稿与表单，但没有真实原生 picker 竞态/长保存冻结 E2E。 | 需桌面本机（原生对话框自动化或人工+故障延迟注入）；可与 B-03/B-11 合并一组桌面测试。 |
| C-08 | att08:144；render §4.2/§5；CH:55-68 | B4：冷启动与纪律 A/B 竞态（IPC 延迟注入、后台刷新期间草稿/确认状态）。 | 仍开放 | att08:144 明列 IPC 延迟注入 NOT_RUN；T3 render 验收以单测/动态守卫/Edge 覆盖 AI 草稿、纪律勾选忙态/焦点与后台刷新；缺真实桌面冷启动 IPC 延迟注入。 | 桌面本地 E2E 可用延迟注入/受控命令回执验证；需真实 WebView2/Tauri。 |
| C-09 | att08:145；att10:143；att11:126；ui1:166；ui2:164；ui3:216 | 系统 125%/150% DPI 真实缩放（非 WebView2 强制缩放/CDP DPR 模拟）。 | 仍开放 | 上述报告均明列系统 DPI NOT_RUN；ui1/2/3 仅模拟 DPR/强制 scale；无 Windows 显示缩放实测。 | 需隔离 Windows 会话或 VM 设置显示缩放 125%/150% 后检查布局/图表/命中；本机修改会影响用户桌面，建议 VM。 |
| C-10 | att11:127；att13:76；att14:80-81；att15:73,76 | 真实 AI 请求与受控回包（供应商成功/超时/取消/过期/格式错误/未知引用、输出边界）。 | 仍开放 | att11:127、att13:76、att14:80-81、att15:73/76 列 NOT_RUN；后续 CH:178/1.5.0.2 有连接校验/草稿/取消逻辑与单测，但无受控回包端到端或真实模型调用验收。 | 本机可先用本地 mock OpenAI 兼容端点做受控回包（不花费用不外发）；真实供应商需用户 Key/同意与网络；两者分开记录。 |
| C-11 | att13:77；att14:80；att15:74；acc152 §4.2；CH:5-36 | 真实财报公告对照、更正版本真实案例、母公司/合并冲突、负基数等财务口径。 | 仍开放 | att13:77、att14:80、att15:74 列真实财报公告/更正版本/母公司合并冲突/负基数 NOT_RUN；1.5.2 已做 schema v3 版本模型、PIT 校验与 CNINFO 仅元数据 live 30 行（acc152 §4.2），但没有真实年报 vs 公告逐项对照/真实更正/合并母公司数据验证；PDF 正文不抓。 | 模型层见 B-21；真实案例需公开披露文件/网络/数据许可，不能自动抓 PDF；本机可用公开文件人工样本，需用户定范围。 |
| C-12 | att13:77；CH:217；PLAN:236,282 | 策略回测与 point-in-time 历史可得性（罗盘 walk-forward/策略回测）。 | 仍开放 | att13:77 列策略回测/PIT NOT_RUN；CH:217 明列 `HISTORICAL_AVAILABILITY_UNVERIFIED` blocker（历史发布时间未验证不伪称完整回放）；无真实 PIT 数据验收或通过的回测报告。 | 与 A-03/B-06/B-07 同源；需先补 PIT 历史数据/许可与口径，本机可行性取决于数据来源。 |
| C-13 | ui1:167；ui2:165；ui3:217；B-01 | 真实 `--serve` 传输失败/恢复（token/HTTP 错误、服务停止、网络恢复）。 | 仍开放 | ui1:167、ui2:165、ui3:217 明列 NOT_RUN；后续真实进程已测 401/403/CSP/双实例（B-01，smoke_release.ps1:166-290），但服务中途停止/网络传输失败/恢复路径无验收。 | 本机可补：真实 serve 进程 + 受控断连/重启客户端，覆盖带/错/失效 token 与 HTTP 错误场景；不需要 VM。 |
| C-14 | ui1:168；ui2:164；ui3:216,220；B-10 | 真实 WebView2/Tauri 原生窗口、chrome、tray/fullscreen，以及真实 Rust `get_data_health`/`get_pack_status`/`get_app_status` 载荷在桌面 UI 的呈现。 | 仍开放 | ui1:168、ui2:164、ui3:216/220 明列 NOT_RUN；现有 Rust 载荷单测/契约检查与 Edge headless demo，但真实桌面 UI 消费这些载荷未验收。 | 需真实桌面会话（本机或 VM）；可与 B-10 合并做一轮桌面 E2E 截图/交互。 |
| C-15a | acc152 §4.2；acc16 §4.2-4.3 | 真实在线公开源隔离读取（CSIndex 当前成份/权重、SSE 510300 份额、东财 fqt=1 广度、CNINFO 元数据）。 | 已覆盖 | acc152 §4.2 记录 CSIndex+SSE live 成功（成份/权重各 300，SSE 9 条最新 12-15）、CNINFO 30 条（orgId 修复后）；acc16 §4.2 记录东财 breadth 2 只有效样本；全部隔离 data-dir、未触碰真实库。 | 已覆盖这些有限实时读取；不全量/不持续/不含真实故障注入（C-05/C-15b）；需网络。 |
| C-15b | ui1:169；ui2:170；ui3:225；C-05 | 真实在线行情/更新源的断网、超时、异常响应、恢复与真实网络故障页面状态。 | 仍开放 | ui1:169、ui2:170、ui3:225 列真实行情/网络失败 NOT_RUN；后仅有限隔离在线成功读取（C-15a）；无实时断网/超时/坏响应/恢复的 UI 与数据层验收。 | 本机可做受控断网/代理故障注入（含界面状态）；真实上游故障不可控，建议 mock/代理。 |
| C-16 | ui3:219；native:136-146；acc152 §4.3 与 §5 用户实测补记 | 「1.5.1 原生 update-agent 全链应用内升级」与「真实 /UPDATEVIEW 原位升级（1.5.1→1.5.2）」的真实应用内链路。 | 已覆盖 | 用户实测 + 总部署只读核对（2026-12-16，acc152 §5）：update.log 21:35 显示 `update-agent started app_pid=26244 target=1.5.2`、等待旧进程退出、staged installer sha256=`55c4ea0f2da34f1f61c196fd75208f5a50886ea7a3ac5d9961f3a0100537ea0e`、`/UPDATEVIEW` + `/D=E:\Shisui`、`installer exited code=Some(0)`、installed FileVersion=1.5.2.0、runtime reported version=1.5.2、success/restart；`update_result.json` status=success/version=1.5.2；注册表卸载项 DisplayVersion=1.5.2.0、InstallLocation=E:\Shisui。 | 已覆盖本次单次真实升级；保留 update.log/update_result.json。边界：仅单次实机、无更新窗口逐步截图；不覆盖 `/S` 静默、卸载、回滚/降级、第二用户、DPI/非 UTC+8（仍见 B-09/C-01 等）；勿以本条关闭剩余矩阵。 |
| C-17 | ui3:221 | 真实剪贴板行为（复制/粘贴与失败提示）。 | 仍开放 | ui3:221 明列真实剪贴板 NOT_RUN，仅模拟复制成功/失败；后续无补测记录。 | 本机桌面可补（隔离测试文本，不涉及敏感信息）；读屏/剪贴板需桌面壳。 |
| C-18 | ui2:168；render；acc152 §4.3 | 真实研究页空态/缺口、AI 复核命令、纪律保存、证据/引用跳转与真实桌面入口。 | 仍开放 | ui2:168 明列 NOT_RUN；后续 T3 覆盖纪律/AI 草稿等模型与 Edge 动态，1.5.2 只验证 HS300 只读页/缺口语义；未做真实桌面 UI 点击与研究全流程。 | 桌面 E2E：使用隔离 data-dir 空库/有数据两种状态，逐项点击并留截图/日志；本机桌面。 |
| C-19 | ui2:169；ui3:223；smoke_release.ps1:268-290 | 应用内实际导入合并写盘（不是冻结预览/仅 API CAS）。 | 仍开放 | ui2:169、ui3:223 明列 NOT_RUN；`smoke_release.ps1:268-290` `SERVE_HOLDINGS_CAS_OK` 通过真实 serve API 保存 1 条持仓并验证冲突，但不是原生选择器导入 merge 全链路；B-11 进一步。 | 本机隔离 data-dir 导入脱敏文件→预览→合并→读回/冲突验证；可与 B-11 合并。 |
| C-20 | audit-12-11:36-40；s7-s9:26-40,87-101；acc152 §2/§4.2 | audit-remediation-2026-12-11 §3 沙箱限制导致的 NOT_RUN（serve 单测/HTTP 端到端、NSIS 构建、单命令门禁）是否已解决。 | 已覆盖 | audit-12-11 §3 当时因 Windows 沙箱阻塞 `GetExtendedTcpTable`/makensis/Node 结合；随后 `s7-s9-remediation` 在正常宿主跑 `scripts/test.ps1` exit 0 `TEST_OK`（Rust 447/Node 132）并完成 1.4.0.8 构建/`SMOKE_OK`（s7-s9:32-40,95-101）；当前 1.5.2 正常宿主 `TEST_OK/SMOKE_OK`（acc152 §2/§4.2）。旧报告原文保留作历史记录。 | 已由后续正常宿主验证销掉；不修改 audit-remediation 报告原文。 |
| C-23 | 用户实测（2026-12-16）；acc152 §5 用户实测补记；repair:68-70 | 「真实用户库 v2→v3 自动迁移」与迁移前备份可用性（1.5.2 首次启动打开原 %APPDATA% 库）。 | 已覆盖 | 用户实测 + 总部署只读核对（本机原库未修改）：`shisui.db` 以只读 immutable 打开，integrity_check=ok、schema_migrations=[1,2,3]；既有行数保持（index_daily 8098、index_valuation 535、macro_series 1725、etf_daily_nav 7232、sync_watermark 17；新研究表 0 行）；`shisui.db.pre-v3.bak` 存在、integrity_check=ok、max migration=2。 | 已覆盖本次真实库 v2→v3 自动迁移；保留 `shisui.db.pre-v3.bak` 作回退点。仍不覆盖真实失败回滚/真实降级演练（仍开放，见 B-09）或其他用户库；不要替用户对真实数据目录再执行迁移操作。 |
| D-01 | 用户核对清单 D；git | recover/qoder-floating-ui 分支（基于 de94073 / 1.4.0.11 的浮动 UI 重设计）仍未评审、未合并。 | 仍开放 | `git rev-list --count main..recover/qoder-floating-ui=11`；分支头 `73db989`，merge-base `de94073`；日志含 spec `6601c8e` + 10 个 UI 实现/收尾提交；无合并提交、无验收记录、非 main 祖先。 | 2026-12-16 用户拍板：安排一次只读评审（11 个提交 vs 当前 main 的冲突、与宋刻账簿/证据账簿/T3 渲染边界/无框架原则兼容性、仍可摘取的样式或交互改进）；倾向评审后归档/关闭、不合并大改，仅把仍适用点另做小提交；评审结论先报用户确认。状态仍开放（待评审）。 |
| D-02 | 用户核对清单 D；CH:177；commit 6027d65；PLAN §9.3:331；PLAN §10.3:364 | S6-3：第二 Windows 用户/共享主机下的 serve 权限边界实机验证（真实第二用户）。 | 仍开放 | `6027d65` 与 CH:177 已实现用户/登录会话绑定并有单测；本账本未找到第二 Windows 用户真实端到端证据；s7-s9/后续报告仍按 NOT_RUN；只在本机当前用户测试。 | 2026-12-16 用户拍板：纳入隔离 VM 矩阵；需真实第二 Windows 用户/测试机验证 token 被拒及数据隔离，先出复测步骤清单与判定标准，由用户授权/执行，不能仅以单测关闭。 |
| D-03 | PLAN §3:166-167；native:146 | 正式 Authenticode 代码签名/SmartScreen 信誉（既定不做）。 | 明确不做 | PLAN:166-167 明确「Authenticode 代码签名：保留 Ed25519 清单签名 + UPDATE_SIGNING.md 的 SmartScreen 取舍；公开分发再议」；native:146 仍将正式签名/SmartScreen 列 NOT_RUN。 | 2026-12-16 用户确认维持明确不做：Ed25519 清单签名 + SHA-256 + UPDATE_SIGNING.md 说明；手动下载可能提示未知发布者已接受；不列欠账。 |
| D-04 | PLAN §8:300 | §8 暂不做清单（统一评分、短线/日内、预测点位、通用爬虫、全 A 股、自动下单、收益承诺）。 | 明确不做 | PLAN:300 明确列为暂不做；1.5.2 只读研究数据未引入评分/交易指令；与 P4/路线边界一致。 | 保持不做；若用户要改变其中某项（如通用爬虫/全A股数据），需重开规格与许可评估。 |
| C-21 | render §6:120；ui-ledger 批次 | undefined | 仍开放 | render §6:120 明列真实 Windows 输入法/OS 级 IME NOT_RUN（本次只有 CDP `Input.imeSetComposition` 触发 DOM composition）；API Key/其他表单真实桌面 IME 同样未验（:125）。 | 需真实桌面中文输入会话（Windows IME）做焦点/组合/提交/后台刷新测试；本机桌面可做，需人工/自动化。 |
| C-22 | render §6:122-123 | undefined | 仍开放 | render §6:122-123 明列 NOT_RUN（仅 headless 原生 JS dialog 事件与 CDP/单页验证）；无后续真实桌面专项。 | 需真实桌面会话做多标签页/原生对话框/写盘/草稿恢复；本机桌面可做，长 RFC 流程可与 B-10/C-14 合并。 |

## 最优先建议（按风险/可执行性排序）

1. **真实安装/更新/回滚剩余矩阵（B-09、C-01、C-04，关联 B-10/B-11/B-12/B-13）**：风险仍最高；2026-12-16 用户实测已给出一次 1.5.1→1.5.2 原生 update-agent + `/UPDATEVIEW` 成功与真实库 v2→v3 自动迁移（C-16、C-23），但仅单次、无更新窗口逐步截图；`/S` 静默安装/升级、真实卸载、失败回滚/真实降级、任务 XML/注册表逐步、隔离 VM/第二用户等仍未覆盖。**需隔离 Windows VM/测试用户 + 旧版安装包**；建议作为下一轮第一优先。
2. **数据层 P2/P3 收口（A-08..A-21、B-29、B-38）**：官方源缺口（ChinaBond/CNI 399673/基金公司净值/SZSE）与统一 reconcile、健康矩阵、pack hash、定时 ETL 未收口；当前 1.5.2 已有 CSV/SSE/部分 CNI/基础健康页可先签收，剩下需网络/许可/产品取舍。先做本机可完成的 reconcile/健康矩阵/pack hash/日历交叉校验与验收材料，再向用户申请外部源许可。
3. **数据正确性的真实入口补测（B-02..B-07、C-05、C-06、B-17）**：本机可做为主——用真实 `--serve` 原始 TCP 测连接上限/慢头、隔离 APPDATA 的 5/4 元缓存双入口回放、旧 Pack 夹具、故障代理注入供应商失败、盘前/盘中时钟夹具、真实数据 ERP/截止回放；不需要 VM 的项目应先做。**B-17 重复证券末行覆盖是当前仍保留的测试语义，需用户决定拒绝/合并/提示**。
4. **真实桌面入口一组跑完（B-08、B-10..B-14、B-16、C-07..C-11、C-14、C-17..C-19、C-21、C-22，D-02）**：桌面 WebView2/Tauri、原生对话框、真实 OCR、系统 IME、计划任务/真实报告、真实 AI 受控回包、真实财报对照、剪贴板、第二用户与系统 DPI；其中桌面/本机可做一组（B-08/B-10/B-11/B-12/B-13/B-14 可测试时区/C-17/C-18/C-19/C-21/C-22），系统 DPI、非 UTC+8、第二用户需隔离 VM/另一账号。
5. **轻量文档/产品决策（A-01、A-04、A-06、B-30、B-35、D-01 等）**：上证50 最小版规格待确认；术语表纳入下一批文档/UI 小修；复盘提醒低优先保留；浏览模式研报按钮口径已定、待实施；真实读屏器（B-35）待补测；D-01 只读评审待安排；上传/SSE/P4/ECharts/旧入口已明确不做或冻结（A-21/A-22/A-23/B-36/C-03/C-04/B-15）。

## 需要用户拍板的事项

- **A-01 上证50 研究卡**：补做（先 CSV/手动财报，还是同步申请 Tushare/巨潮许可做自动源）/降级为不承诺/取消并更新路线图与 §6/§7.2/§8。
- **旧 P2/P3 取舍**：B-36 ECharts 5.5.1 维护（冻结或排期升级）、B-35 真实读屏器验收、B-30 浏览模式研报按钮能力口径、A-06 复盘提醒、A-04 术语表、A-22 上传、A-23 SSE 热刷新、A-21 P4 可选官方文件采集器、A-19 基金持仓/宏观扩展哪些划为不做。
- **历史 NOT_RUN 的补测边界**：2026-12-16 已拍板：旧 1.2.15/1.3.3/1.4.0.8 入口不追溯（C-03/C-04/B-15 → 明确不做）；只验当前 1.5.2+ 真实 `/S`、`/UPDATEVIEW`、跨版本原位升级/卸载/回滚（B-09/C-01）与第二 Windows 用户（D-02）、非 UTC+8（B-14）、DPI（C-09）。VM 矩阵先出复测步骤清单与判定标准，由用户授权/执行。
- **D-01 `recover/qoder-floating-ui` 分支**：当前分支头 `73db989`，merge-base `de94073`，领先 `main` 11 个提交（不是清单所说的 10 个：含 spec 提交 `6601c8e` + 10 个实现/收尾）；需安排独立评审/合并、保留为实验或归档，不应自动合入。
- **D-03 正式 Authenticode 签名/SmartScreen**：既定明确不做（保留 Ed25519 更新签名 + 文档警示）；若公开发布策略变化需重新评估。
- **外部数据许可**：ChinaBond/CNI 399673/基金公司官网/SZSE/Tushare/历史 PIT 发布时间数据等，部分不是纯工程问题，需用户授权/申请/确认条款。

## §8 防遗忘清单逐项对照（全部仍为 `[ ]`，本账本不自动勾选）

| §8 原条目 | 账本对应 | 当前判定 |
| --- | --- | --- |
| 2.0 研究 spike | A-02 | 仍开放 |
| 1.4.0 ETF 罗盘（四问/情景/日志/代表性 ETF/证据/回测报告） | A-26 主体已覆盖；A-03 回测报告/样本外口径仍开放 | 部分已覆盖、整体仍开放 |
| 1.5.0 上证50 研究卡 | A-01 | 仍开放 |
| 1.6.0 沪深300/PIT/自动化 | A-18/C-15a 等为 1.5.2 已交付增量；原 1.6.0 完整路线图（历史官方源/全量自动化/全市场广度等）未完成 | 仍开放；本账本不宣称完成 1.6.0 |
| 1.7.0 海外域 | 未开始（未来路线，不属 1.5 前欠账） | 未到期/未完成（保持 `[ ]`） |
| 1.8.0 黄金配置域 | 未开始（未来路线） | 未到期/未完成（保持 `[ ]`） |
| 2.0.0 产品完成度里程碑 | 未开始（未来路线） | 未到期/未完成（保持 `[ ]`） |
| 术语表与新手解释 | A-04 | 仍开放 |
| 决策日志导出/复盘提醒 | A-05 已覆盖导出；A-06 复盘提醒仍开放 | 部分已覆盖、整体仍开放 |
| 数据健康页与 pack 状态在罗盘页可见 | A-07 已覆盖（完整数据层矩阵另见 A-14） | 已覆盖（待用户确认是否勾选） |
| 暂不做（统一评分/短线/预测点位/通用爬虫/全A股/自动下单/收益承诺） | D-04 明确不做 | 明确不做 |

## 核对边界与未纳入统计的事项

- §8 的 1.7.0/1.8.0/2.0.0 与完整 1.6.0 属未来/未完成路线，未按「前序欠账」计入上表行数；PLAN §8 保持 11 项全部 `[ ]`。
- 1.5.2 自身已交付的增量（schema v3、CSIndex/CSV、SSE 510300 份额、HS300 MA200 广度、opt-in 公告元数据、CLI/report 段、只读页签）已在 A-18/B-21/C-15a 等作为「已覆盖（限定范围）」登记；2026-12-16 用户实测另限域覆盖真实库 v2→v3 自动迁移（C-23）与单次应用内 1.5.1→1.5.2 更新（C-16）；不代表完整 1.6.0、深圳/全市场、真实桌面验收或剩余真实安装矩阵。
- repair-batch 的 DATA-05 等旧 NOT_RUN：真实用户库 v2→v3 自动迁移已由用户实测（2026-12-16，C-23）限域覆盖（只读核对完整性、迁移版本与备份；本账本未替用户执行迁移），旧桌面壳与其他真实入口仍按 B-10/B-11 等开放；不要替用户再对真实数据目录执行迁移操作。
- 旧验收报告 `audit-remediation-2026-12-11` 的 §3 NOT_RUN 已由后续正常宿主 TEST_OK 解决（C-20）；旧报告原文保留，不改写。
- 条件触发项 `T4`（1.6.0 后独立 worktree）与 `T6`（不排期）见 PLAN §12；不属于前序版本欠账，仍不排期/不宣称完成。
