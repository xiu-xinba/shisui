# 拾穗 · 交付计划

> 最后更新：2026-12-21
> 本文件是交付顺序与范围的单一来源；设计细节见 `docs/design/`、`docs/rules/`、`docs/acceptance/`。
> 状态：`进行中` / `待开始` / `条件触发` / `顺延` / `不做` / `已完成`。
> 计划变更需在对话中确认后更新本文件；每项改动仍按独立提交、复核后进入下一步。

## 0. 当前基线

- 最新已发布版本：**1.5.3**（2026-12-21，三段 patch 小版本，不占用/不宣称完成 1.6.0；Cargo/tauri=`1.5.3`、`installer/version.4th=0`、安装器/PE 四段=`1.5.3.0`、Web 预览=`1.5.3-web`、包 `Shisui-Setup-1.5.3.exe`、tag `v1.5.3`）。构建提交 `7f81ae5181115a652a412e3512acf94e2295d6cf`（在 `de387ea chore(release): prepare 1.5.3` 之上修复构建/发布脚本 `--version-info` 含空格路径引号与完整性标签，source_clean=true），安装包 27,576,564 B，SHA-256 `3cbed5ed29f90ed077e962d36733980da5b536e6a29098c14b983f0f27b17c22`；payload `Shisui.exe` SHA-256 `9337c11407fbeb9cc244bfab5691fbb50b4d2ac789177da9de62fa767706fffe`，helper SHA-256 `ccff5be793fdb6d0693fc03008cc1d2938080f74e47131623a92448895a76c35`；`main` 与 annotated tag `v1.5.3`（`5d5b122a`）已推送；GitHub Release `v1.5.3`（Latest）已发布并上传安装包，API asset digest/size 与回下 SHA-256 一致；本地更新源 `%APPDATA%\ashare-quant\updates\latest.json` 已签名切换到 1.5.3（latest SHA-256 `64bffdef36a692d82aaf309d648ea6ae84d33cad8b938c85ec95e6912cf0d639`，openssl 独立验签 `Signature Verified Successfully`）；云端 CI run `50650780601` success（8m36s），文档提交 `ba45fba` CI run `50687358806` success；验收记录见 [v1.5.3 发布验收](acceptance/shisui/1.5.3-2026-12-21/report.md)。
- **1.5.3 用户实测（2026-12-21）**：用户从 `1.5.2` 桌面版应用内升级到 `1.5.3` 完成（全程约 8.5 秒）；只读核对（未改用户数据）：注册表 `DisplayVersion=1.5.3.0`、`InstallLocation=E:\Shisui`；`update.log` 18:26 显示 `staged installer sha256=3cbed5ed...c22`、`/UPDATEVIEW /D=E:\Shisui` `exit=Some(0)`、`installed FileVersion=1.5.3.0`、`runtime reported version=1.5.3`、`update_result.json` `status=success`/`version=1.5.3`。`/S` 静默、卸载矩阵、跨目录回滚与第二用户仍为 NOT_RUN，详见 [v1.5.3 发布验收](acceptance/shisui/1.5.3-2026-12-21/report.md) §6。
- 上一已发布版本：**1.5.2**（2026-12-16，三段 patch 小版本，不占用/不宣称完成 1.6.0；Cargo/tauri=`1.5.2`、`installer/version.4th=0`、安装器/PE 四段=`1.5.2.0`、包 `Shisui-Setup-1.5.2.exe`、tag `v1.5.2`）。构建提交 `988561e612fcbe5cd24197f512f7129b2ad0ba96`（`chore(release): prepare 1.5.2`，source_clean=true），安装包 27,482,675 B，SHA-256 `55c4ea0f2da34f1f61c196fd75208f5a50886ea7a3ac5d9961f3a0100537ea0e`；payload `Shisui.exe` SHA-256 `fc84830f499ed5291314435a9c04bbb57f7a13ce5ea247a934f395852b7b24b4`，helper SHA-256 `22240944fb6e6793f9df80e06b874d87f5514725c5d4a25105ef0a9127fc515b`；`main` 与 annotated tag `v1.5.2` 已推送；GitHub Release `v1.5.2`（Latest）已发布并上传安装包，API asset digest/size 与重新下载 SHA-256 一致；本地更新源 `%APPDATA%\ashare-quant\updates\latest.json` 已签名切换到 1.5.2（latest SHA-256 `5e255025e76d826b11d077505db49fef10e0ba4616df1065db13f590bbead40b`，openssl 独立验签 `Signature Verified Successfully`）；发布准备 CI run `49804402120` success。
- **1.5.2 用户实测（2026-12-16）**：用户从 1.5.1 桌面版应用内升级到 1.5.2 完成、反馈使用暂无异常；总部署本机只读核对（未修改文件）：注册表卸载项 `DisplayVersion=1.5.2.0`、`InstallLocation=E:\Shisui`；`%APPDATA%\ashare-quant\updates\update.log` 21:35 显示原生 `update-agent`（`app_pid=26244 target=1.5.2`）等待旧进程退出、staged installer `sha256=55c4ea0f...7ea0e`、`/UPDATEVIEW` + `/D=E:\Shisui`、`installer exited code=Some(0)`、`installed FileVersion=1.5.2.0`、`runtime reported version=1.5.2`、success/restart；`update_result.json` `status=success`/`version=1.5.2`；真实库 `shisui.db` 只读 immutable：`integrity_check=ok`、`schema_migrations=[1,2,3]`、既有行数保持（`index_daily` 8098、`index_valuation` 535、`macro_series` 1725、`etf_daily_nav` 7232、`sync_watermark` 17；新研究表 0 行），`shisui.db.pre-v3.bak` 存在、`integrity_check=ok`、max migration=2。边界：仅单次实机、无更新窗口逐步截图；`/S` 静默、卸载、失败回滚/真实降级、第二用户、DPI/非 UTC+8 仍为 NOT_RUN，详见[1.5.2 验收补记](acceptance/shisui/1.5.2-2026-12-16/report.md)。
- 历史已发布版本：**1.5.1.0**（2026-12-16，`v1.5.1`；用户确认版号，按仓库四段约定 Cargo/tauri=`1.5.1`、`installer/version.4th=0`，安装器/PE 四段=`1.5.1.0`，发布包 `Shisui-Setup-1.5.1.exe`）。构建提交 `003b1f0`（`003b1f0fcd03554fa05e5d94fb06c46a1fd252fd`，工作区干净），SETUP 27,347,309 B，SHA-256 `0e803cb0d3ee116631e77b4eb6782af9a756e46ae916ac99677f2cd4ed456793`；`main` 与 annotated tag `v1.5.1` 已推送；GitHub Release `v1.5.1`（Latest）已发布；本机 `%APPDATA%\ashare-quant\updates\latest.json` 已签名切换到 1.5.1。上一已发布版本 **1.5.0.2**（2026-12-16，`3a5c6f6`，包/哈希见 §13；含旧 PowerShell 更新助手）。
- 本轮基线：原生安装/更新 helper 代码提交 `1c013e5` + `setup.nsi` BOM 修复 `9ee636e` + 1.5.1 版本/文档 `003b1f0`；验收记录 `docs/acceptance/shisui/native-update-chain-2026-12-16/report.md`。push 触发的 CI run `49755961943` 成功（`conclusion=success`，job `test` 6m38s，全部步骤通过；详见验收报告 §8）。
- 代码基线：历史 1.5.0 = `4aaebf7`；1.5.0.1 = `8643e12`；1.5.0.2 = `3a5c6f6`；当前本地 `main` 含 T1/T2、2026-12-16 修复批及本轮原生 helper 链路；轨道上另有本地未合并的 `recover/qoder-floating-ui`（待评审）。
- 版本策略：功能轮升三段位并归零 `installer/version.4th`；微内容轮只升四段；四段版本默认只 push `main`，GitHub Release 仅在用户明确要求时（v1.4.0.11 / v1.4.0.12 / v1.5.0.1 为例外）。
- 安装包不随包分发市场数据；数据目录 `%APPDATA%\ashare-quant` 升级不删。
- **本次发布（2026-12-16 已完成）**：**1.5.2**（1.5.x 小版本/patch，用户决定；不占用、不宣称完成原 1.6.0 路线图）。版本约定：Cargo/tauri=`1.5.2`、`installer/version.4th=0`、安装器/PE 四段=`1.5.2.0`、包 `Shisui-Setup-1.5.2.exe`、tag `v1.5.2`。发布准备提交 `988561e`、构建/发布/CI/哈希与迁移演练记录见 §13 与 [v1.5.2 发布验收](acceptance/shisui/1.5.2-2026-12-16/report.md)；原 1.6.0 路线图（沪深300 完整域/自动化/历史成分官方源等）仍未完成，§8 清单保持 `[ ]`，前序欠账与 NOT_RUN 未清。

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
- **原 P2：OCR / 桌面互斥已落地**（A-24/A-25）；**上传 / SSE 热刷新按 2026-12-16 用户拍板明确不做并从顺延队列移除**（见下「明确不做」）。
- P1b 已合并；数据层 UI（pack 状态/健康页）在 P0.2 契约后开始。

### 条件触发（不排期）
- app.js 按页面渐进抽取：下次重做某页时抽该页 render/wire；不整体拆 IIFE。
- `core/data.rs` / `main.rs` 再分层：新增数据源或继续膨胀时。
- 复杂命令按需 typed args：不做全局 typed router。
- P1b 收尾：普通 http 无 token 的 demo 状态（恢复 adapter 或显式不支持并隐藏 demo 控件）；serve 报告卡副标题“工作日 16:10”与禁用任务开关的文案统一。

### 明确不做
- **上传 / SSE 热刷新（2026-12-16 用户决定）**：明确不做并从顺延队列移除。理由：本地个人工具优先手动刷新/导入；上传涉及隐私、服务端边界且无明确需求；SSE 实时推送缺授权实时源且非本地研判必需。未来有明确需求/实时源另立规格。
- **可选/通用官方文件采集器（P4，2026-12-16 用户决定）**：明确不做；只保留已接入的定向固定来源（CSIndex/SSE/CNINFO 等），不做通用爬虫/通用采集器。
- Authenticode 代码签名：保留 Ed25519 清单签名 + `UPDATE_SIGNING.md` 的 SmartScreen 取舍；2026-12-16 用户确认维持明确不做（手动下载未知发布者提示已接受）；公开分发再议。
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
- **1.3.14.2（建议）**：2026-11-26 只读检验 P1 整改通过后发布；四段 bug-fix。若选择不单独 hotfix，P1 必须全部并入 1.3.15，不得跳过。
- **1.3.15**：审计 P1 全部整改 + P1 数据包/离线/健康页通过复核后发布；三段功能轮，`version.4th=0`。**审计 P1 未清空前 1.3.15 不发布。**
- **1.4.0**：ETF 决策罗盘（宽基 + 红利低波；四问/情景/决策日志/回测门槛）。
- **1.5.0**：上证 50 研究卡（手工/CSV 财报、行业模板；无买卖信号）。
- **1.6.0**：沪深300 + point-in-time 成分 + 财报/公告管线评估 + ETF 份额/广度。
- **1.7.0**：海外域（标普500 + 纳指100 + 美债/汇率/QDII 溢价）。
- **1.8.0**：黄金配置域（国内黄金ETF + SGE 基准 + 实际利率/美元/通胀/溢价；独立框架）。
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
- **2026-12-16 用户拍板**：**补做最小版**（不单独开旧 1.5.0 补丁），列为 **1.6.x 独立批次**：只读个股研究卡（先 50 只名单）、5 类行业模板（银行/保险/券商/周期/消费）、手工/CSV 财报（复用 research/schema v3；现有自动财报抓取仅作可选辅助）、质量/估值/风险/缺口卡；不接 Tushare/第三方付费源（另行许可申请）、不评分、不买卖信号。先出[小规格、工作量拆解与提交顺序](superpowers/specs/2026-12-16-sse50-research-card-minimal-design.md)；**2026-12-17 用户已确认口径并开工**（见下）。
- **2026-12-17 实现记录（1.6.x 独立批次，仅本地提交；版本仍 1.5.2，未 push、未发布）**：按用户确认的最小版落地 6 步顺序（第 1 步规格 `59dbd71` 已于此前 push；本轮 5 个本地提交 `70a88ff` → `a1cf669` → `9390db8` → `457b9e8` → 本验收/文档提交）。交付：官方 000016 `2026-12-16` 静态 50 行名单（来源 URL/获取时间/SHA-256 见验收）+ `sse50-card/v1` 五类模板（6 银行/3 保险/3 券商/14 周期/4 消费/20 待归类）；15 列手工财报 CSV 的 dry-run/逐行错误/版本差异与 schema v3 事务导入（保留版本/PIT、失败回滚、不改旧导入）；质量/估值/风险/缺口四类只读卡与中性结论、缺失「暂无」+原因码；研判页「上证50研究」只读子页签（不新增顶级导航）与分离的桌面专用 CSV 表单（T3 后台刷新不触碰）、只读命令 `get_sse50_research` 与仅 Tauri 的 `preview/import_sse50_financials_csv`（serve/demo 显式 unsupported+仅桌面版）。验证：新增 Rust 11 测/Node 2 测先失败后通过；门禁 `TEST_OK`/`SMOKE_OK`（Rust 550 passed、helper 6、Node 199）；真实 debug `--serve` 隔离入口只读名单/四卡/本地估值事实与桌面专用拒绝探针通过；**真实 Tauri/WebView2 新页签视觉交互与桌面 CSV 确认导入 GUI 路径 NOT_RUN**，桌面 release 仍为旧 1.5.2 未替换。验收见 [上证50 最小研究卡验收](acceptance/shisui/sse50-minimal-2026-12-17/report.md)；账本 A-01 与 §8 保持原状态，待用户验收后再改。

### 7.3 1.6.0 沪深300 + 自动化 + 历史成分

- point-in-time 成分，避免幸存者偏差；财报/公告管线经 spike 后接入；ETF 份额/净流入、广度（% above MA200）在本轮补齐数据源后再上。
- 不把回测当未来；所有规则 walk-forward、样本外。
- **1.6.0 路线图（未完成，不宣称交付）**：point-in-time 历史成分官方源、完整沪深300 域、全量自动化（含 08:45 定时任务等）仍未完成；§8 的 1.6.0 清单保持 `[ ]`。
- **2026-12-16 已落地并随 1.5.2 小版本发布的增量（不占用 1.6.0 版本号）**：[2026-12-16-1.6.0-hs300-automation-pit-plan.md](superpowers/plans/2026-12-16-1.6.0-hs300-automation-pit-plan.md) 中已实现的部分（T5、schema v3 严格 PIT 财报版本、CSIndex 当前快照+CSV、SSE 份额/估算流、HS300 成分等权 MA200、opt-in 公告元数据、Pack、CLI/`--report` 只读段、命令与研判页只读「沪深300研究」页签）按用户决定以 **1.5.2** 小版本发布；该计划文件保留为历史设计/验收记录，不表示 1.6.0 完成。验收见 [1.5.2 发布验收](acceptance/shisui/1.5.2-2026-12-16/report.md) 及 [研究数据实现验收](acceptance/shisui/1.6.0-2026-12-16/report.md)。
- **1.6.0 后续项（不属本轮必需，未排期）**：08:45 晨间可选同步计划任务（必须默认关闭 opt-in、独立提交、参数纯函数测试，不默认创建）；Tushare `index_weight`/`etf_share_size` 可选 provider（需用户 token/积分与条款确认）；SZSE 官方份额二次 spike；巨潮 PDF 正文解析（当前仅 opt-in 元数据、不抓 PDF）；全市场 A 股广度（当前仅沪深300成分等权，全市场保持 missing）；历史成分官方源。

### 7.4 1.7.0 海外域：标普500 + 纳指100 + 美债

- 范围：标普500（宽基）、纳指100（成长）、美债收益率、美元/人民币、QDII 溢价、美国交易日/时区；独立页、独立风险提示。
- 美债优先 U.S. Treasury 官方 par yield（10Y、2Y、2s10s；10Y TIPS 实际收益率可选）；不用商业聚合器替代官方基准。
- 标普500/纳指100 的指数与估值先做许可/来源 spike：官方指数估值可能受许可限制；未获许可时只展示指数水平/趋势 + QDII ETF 价格/净值/溢价，估值标 `missing`，不用第三方估值冒充。
- 标普500 与纳指100 高度重叠：展示重叠/集中度，不合并评分，不把两只 QDII 暴露相加当分散。
- 汇率/时区：USD/CNY、美东交易日 vs A 股；QDII 溢价必须同日/同币种，不得跨日错配。
- 不复用 A 股 PE/股息/股债差；不混入 A 股罗盘。
- **2026-12-22 最小只读版 + NYSE Rule 7.2 交易日历落地（版本仍 `1.5.4`，未占用 `1.7.0` 发布号）**：完成上游实时 Spike 与规格 [overseas-domain-1.7.0.md](rules/overseas-domain-1.7.0.md)，交付 `core/us_calendar.rs`（NYSE Rule 7.2 常规 10 假日含周六元旦特例、EST/EDT 夏令时转换、目标美东交易日与跳假日滞后统计）、独立海外域模块 `core/overseas.rs`（`shisui-overseas/1`：U.S. Treasury 官方 par/real yield CSV、CFETS USD/CNY 中间价、`100.SPX`/`100.NDX100` 日线与 MA200、513500/513100/159941 同日同币种 CNY 折溢价及 `NAV_LAGS_CLOSE`/`OVERSEAS_INDEX_STALE`/`US_TREASURY_STALE` 标定、重叠提示、官方估值许可闸门 `OVERSEAS_INDEX_VALUATION_UNLICENSED`）、`source_registry`/`pit` 登记、`get_overseas_research` 命令（`spawn_blocking`）及研判页「海外观察」只读子页签与 demo 适配。§8 `1.7.0` 仍保持 `[ ]`（官方许可指数估值与实机 GUI 验收待后续）。验收见 [1.7.0 海外观察验收](acceptance/shisui/overseas-170-2026-12-22/report.md)。

### 7.5 1.8.0 黄金配置域（国内黄金 ETF）

- 独立商品/避险域，**不复用 PE/股息/质量**；不进入股票 ETF 罗盘，不统一评分。
- 范围：国内黄金 ETF（如 518880/518800/159934；按规模/流动性/费率做代表性规则）、SGE Au99.99 基准、人民币金价、溢价/折价、跟踪/费率/规模/流动性；实际利率、美元、通胀预期、央行购金/ETF 流向等宏观证据（有源才上，缺失标 `missing`）。
- 数据：SGE 官方 Au99.99；国内黄金 ETF 净值/价格；美债 10Y 实际收益率（TIPS）作机会成本；美元/人民币；LBMA/国际金价若许可未确认则先不使用。
- 输出：配置情景/触发条件/反事实/风险预算；用户自定批次；不输出目标价/买卖指令。
- 风险：黄金无现金流，不能套用估值分位；实际利率/美元/通胀数据缺失时只展示溢价/趋势/缺口。

### 7.6 2.0.0 产品完成度里程碑

- 统一报告引擎按域组装；AI 只解释证据，禁止加减仓/仓位百分比/买卖时点；年度复盘；最终 UX/术语表/可解释性收口。
- 所有域已通过 1.x 小步发布；2.0.0 不引入大重构、不一次性搬 `app.js`/`data.rs`。

### 7.7 已定取舍

| 问题 | 决定 |
| --- | --- |
| 2.0 是否含个股 | 不含；1.5.0 再上上证50 |
| 个股先上证50 还是沪深300 | 上证50（1.5.0），沪深300 1.6.0 |
| 海外域范围 | 1.7.0：标普500 + 纳指100 + 美债/汇率/QDII 溢价；不混 A 股 |
| 标普500/纳指100 关系 | 展示重叠/集中度，不合并评分，不把 QDII 暴露相加当分散 |
| 海外指数估值许可 | 未获许可只做水平/趋势 + QDII 溢价，估值 `missing`，不找第三方冒充 |
| 黄金 | 1.8.0 独立商品/避险域；不复用 PE/股息/质量，不进入股票 ETF 罗盘 |
| 财报数据 | 先手工/CSV；自动源 spike 后决定 |
| 罗盘输出 | 情景/条件/反事实/风险预算；批次比例只作 用户自定义计划 |
| 合规措辞 | 决策辅助/情景分析/证据整理，不写投资建议 |
| 数据包与 2.0 顺序 | 数据层 1.3.15 先完成，再开 1.4.0 |

### 7.8 风险闸门

- 技术指标必须用复权/总收益序列；月/周线、分红、ETF 跟踪误差先定口径。
- 历史底部/顶部观察不能直接当阈值；事前规则 + walk-forward + 样本外，不通过不出阶段结论。
- 无数据就 `missing`，不代填、不把旧数据当当日；ETF 质量/份额/广度数据源未落地前不承诺。
- 海外：官方指数/估值许可未确认时只做水平/趋势 + QDII 溢价；美债用官方 par yield；QDII 溢价必须同日/同币种；美东/A 股日历与时区显式标注。
- 黄金：无现金流，不能套估值分位；实际利率/美元/通胀缺失只展示溢价/趋势/缺口；不混入股票评分。
- 不统一评分、不做交易指令、不承诺收益、不做通用爬虫。

## 8. 2.0 后续工作 / 防遗忘清单

> 逐项当前状态、证据与建议见[前序版本欠账账本](acceptance/shisui/backlog-ledger-2026-12-16/report.md)（2026-12-16 核对；用户实测与 2026-12-16 用户拍板后按行重算，共 92 行：已覆盖 35 / 仍开放 48 / 明确不做 9 / 无法确认 0）。本清单保持全部 `[ ]`；「已覆盖」候选仅在用户确认后才可勾选，不自动勾（原计 11 项全保留）。拍板注记：术语表保留待办、纳入下一批文档/UI 小修；复盘提醒保留低优先；上传/SSE/P4 明确不做；ECharts 5.5.1 冻结不主动升级；旧 1.2.15/1.3.3/1.4.0.8 入口不追溯；浏览模式研报按钮口径已定（serve/demo 依赖本机文件/OCR/写盘按钮统一禁用标「仅桌面版」，Tauri 全可用，待实施）；均不自动勾选。 2026-12-16 本机补测后 B-02（真实 --serve 连接上限/慢头超时）、B-05（旧 manifest 磁盘加载/国债降级 fixture）、B-30（浏览模式研报按钮口径小修）改已覆盖；其余数据正确性项/Step2/VM 仍开放或 NOT_RUN，详见[本机补测验收](acceptance/shisui/backlog-local-verification-2026-12-16/report.md)。 2026-12-17 补充轮：C-05（本地受控上游故障注入）、C-06（5/4 元短长缓存双入口离线回放）、B-29（内置日历落盘/重载+交叉校验 fixture）改已覆盖（各有限定，见[本机补测验收](acceptance/shisui/backlog-local-verification-2026-12-16/report.md) §5）；B-06/B-07 仅复跑既有 fixture，真实数据入口仍开放；Step2 桌面 E2E 已用 Windows MCP 在真实 1.5.2 窗口完成托盘/窗口/单实例/任务报告只读/更新弹层(无更新)/原生选择器与 OCR 预览等子集，确认合并写盘等仍 NOT_RUN（相关账本行仍开放；见验收 §6 与 desktop-e2e-2026-12-17/report.md）。

- [x] 2.0 研究 spike：数据就绪矩阵（指标→源→频率→许可→缺失策略）、复权/总收益与月/周线口径、阈值/状态机、walk-forward 回测方案。（2026-12-21 已定稿于 [`docs/rules/research-spike-2.0.md`](rules/research-spike-2.0.md)）
- [x] 1.4.0 ETF 罗盘：四问、情景/触发/反事实/风险预算、决策日志、代表性 ETF 规则、证据/缺口/日期、回测报告。（2026-12-21 主体 `A-26` + 真实 6 指数隔离样本外诊断报告 `A-03` 已冻结于 [`compass-walkforward-2026-12-21/report.md`](acceptance/shisui/compass-walkforward-2026-12-21/report.md)；8 项策略准入阻断诚实保留 `conclusion_allowed=false`，历史 PIT 另留 `B-07`/1.6.0）
- [x] 1.5.0 上证50 研究卡：手工/CSV 财报、行业模板、质量/估值/风险/缺口卡；无买卖信号。（2026-12-21 确认：最小版已随 `v1.5.3` 发布，真实桌面 GUI 路径留 B-10/C-18 `NOT_RUN`）
- [ ] 1.6.0 沪深300/PIT/自动化：财报/公告管线 spike、历史成分、ETF 份额/净流入、广度。
- [ ] 1.7.0 海外域：标普500 + 纳指100 + 美债/汇率/QDII 溢价/时区；先做指数估值许可、U.S. Treasury 官方 par yield、美国日历/时区、QDII 同日溢价 spike。
- [ ] 1.8.0 黄金配置域：国内黄金ETF + SGE Au99.99 + 实际利率/美元/通胀/溢价；独立框架，不用 PE/股息/质量。
- [ ] 2.0.0：统一报告/AI 证据解释/年度复盘/术语表/最终 UX；仅在所有域完成后。
- [x] 术语表与新手解释：PE 分位、ERP、MA200、折溢价、跟踪误差、风险预算。（2026-12-21 `6361c74` 已完成并经用户确认勾销）
- [x] 决策日志导出/复盘提醒（本地，不构成建议）。（导出 JSON `A-05` + 本地复盘提醒 `A-06`/`8a954c6` 双项齐备）
- [x] 数据健康页与 pack 状态在罗盘页可见（1.3.15/1.4.0 契约）。（2026-12-21 确认勾销；完整数据层矩阵另见 `A-14`）
- [ ] 暂不做：统一评分、短线/日内、预测点位、通用爬虫、全 A 股、自动下单、收益承诺。

## 9. 2026-11-26 只读检验整改（发布阻断）

审查基线 `1064b9c`。报告质量高；总部署抽查 P1 代码路径后确认全部成立。**P1 全部作为发布阻断**：1.3.14.2（若做 hotfix）或 1.3.15 发布前必须清空；P2 分批处理，P3 条件处理。本报告不直接改代码。

### 9.1 P1 阻断清单

| ID | 问题 | 处理批次 / owner |
| --- | --- | --- |
| H1 | 同一服务两个标签页静默覆盖已保存持仓；保存无基线版本 | Audit A；软件端 store/commands + 网页端冲突 UI；先定 revision 契约 |
| H2 | OCR 新截图失败后，新原图 + 旧批次已核对行可混用 | Audit A；网页端批次原子更新/清理 |
| H3 | 涨跌家数空响应仍 0/0/0 标 available；缺失报价/冻结证据仍显示有效温度/涨跌/量能 | Audit B；软件端 data/report/research；先修 breadth 空响应→备源/缺失 |
| H4 | 结构分化两侧各取自己的 20 日窗口，可能比较不同日期 | Audit B；软件端按共同交易日对齐，不足标缺失 |
| H5 | 日报用 breadth 日期命名，可能覆盖上一交易日历史报告 | Audit B；软件端明确目标日/校验核心行情日期/保护历史 |
| H6 | 研报校验失败后原正文仍可保存/导出，Markdown 省略错误 | Audit C；软件端生成/保存/导出共用门槛 |
| H7 | 导入研报的 snapshot id 可直接拼入保存/导出路径 | Audit C；软件端本地派生固定 ID + 边界校验 |
| H8 | 应用内 `/UPDATEVIEW` 升级跳过组件页，可能自动新增日报任务；子进程返回码未处理 | Audit C；软件端/installer 保留原状态、处理失败 |

### 9.2 顺序与发布

1. 先完成当前 P1.3a（计划任务改回工作日）与网页 P1.3.1 文案。
2. **Audit A 写安全**：H1 + H2；H1 先定后端 revision/冲突契约，再改网页。
3. **Audit B 数据完整性**：H3 + H4 + H5；必须在 P1.4/pack 之前完成，不能拖到 P1.6。
4. **Audit C 研报/更新**：H6 + H7 + H8。
5. 再进 P1.4 CSIndex 日线 → P1.5 pack → P1.6 离线/降级 → P1.7 pack API/UI。
6. **建议 1.3.14.2 hotfix**：Audit A+B+C 通过后发布，先修当前安装版的数据丢失/报告/研报/升级风险；随后 1.3.15 数据层。若不单独 hotfix，P1 全部并入 1.3.15。

### 9.3 P2 / P3 处理原则

- **建议升为 1.3.14.2/1.3.15 前必修（P2 高优先）**：同批导入重复证券末行覆盖（数据丢失）、行情来源/回退/报价日期标签、raw 归档请求级元数据与成对可见性、日报与界面成本口径、财报口径/更正版本、研报模板范围、ETF 跟踪窗口时效、AI 外发告知、AI 实际连接目标校验与 HTTPS、更新安装绑定已校验哈希、CI 安装/升级/发布链测试与 `--locked`。
- **P2 其余**：日历年度覆盖与生产 K 线交叉校验、浏览模式研报按钮能力、AI 草稿/保存竞态、serve Windows 用户级权限边界（共享主机风险）等，按数据层/安全/更新批次排。
- **P3**：均线等值中性描述、Copilot 无限/已用完、模型选择器键盘/读屏、ECharts 版本维护；随相关页面或依赖轮处理。
- **不把报告当 2.0 阻塞**：2.0 路线不变；但 1.3.15 发布前必须清空 P1，P2 高优先项按上述门槛处理。

## 10. 2026-12-05 只读复检整改（基线 1.4.0.1 / `0d41deb`）

GPT 复检报告结论 `CHANGES_REQUIRED`。总部署抽查 P1 代码路径：P1-05/P1-06/P1-07/P1-08/P1-09 成立；P1-02 的预览清理时序、P1-01 的演示 CAS 与 serve 默认数据目录成立；P1-03/P1-04 与上轮 H3/H6 边界一致。**1.4.0.1 的演示罗盘串指数是本轮修复引入的回归**（前端改传 `indexCode`，演示适配器仍只读 `index_code`）。

### 10.1 P1 清单与批次

| ID | 问题 | 批次 |
| --- | --- | --- |
| P1-01 | 持仓版本检查跨进程/演示并发窗口 | W1（演示 CAS）+ S3（serve 强制隔离数据目录） |
| P1-02 | 新截图失败/关层后旧 OCR 批次失原图 | S3 |
| P1-03 | 乐咕全零/快照坏字段/缺量仍生成有效温度、涨跌、量能 | S4 |
| P1-04 | 研报二次校验清掉首次错误；标题/清单未校验；降级原因被覆盖 | S5 |
| P1-05 | 日线主源非空即止，挡住完整备源；短序列进缓存 | S1 |
| P1-06 | Pack 把同日冲突国债恢复为有效值 | S1 |
| P1-07 | 罗盘 PE 冲突覆盖/旧值分档；ERP 跨七日 | S2 |
| P1-08 | 罗盘「低估确认」用综合趋势投票而非预注册（收盘>MA200 且周 MACD>0） | S2 |
| P1-09 | 罗盘无独立评估截止；历史可得性未验证 | S2 |
| — | 1.4.0.1 演示罗盘串指数（回归） | W1 |

### 10.2 顺序与门禁

1. **W1** 演示六指数身份 + 演示持仓 CAS；**S1** 行情主备源完整性 + Pack 冲突/回滚。两项独立提交，合并为 **1.4.0.2**（四段）。
2. **S2** 罗盘规则（P1-07/08/09）→ **1.4.0.3**；P1-09 的历史可得性在数据源无发布时间时写入 blockers 标 `unverified`，不做伪回放。
3. **S3** 持仓/OCR（P1-01 跨进程用 serve 强制 `--data-dir` 隔离；P1-02 预览延迟清理）。
4. **S4** 缺失数据（P1-03）；**S5** 研报（P1-04）；**S6** 发布与安全（H8 任务返回码、更新哈希绑定、serve 令牌用户隔离、AI 外发与连接目标校验、CI `--locked`/交付链）。
5. **1.5.0 上证50 在 P1-01..09 清空前不启动**；P2 按域跟进，P3 条件处理。

### 10.3 P2/P3 原则

- P2 高优先纳入对应批次：Pack 回滚/更新倒退/离线回读、来源时效标签、日历覆盖、raw 归档配对、导入重复/成本口径、财报版本/研报范围/落盘失败、浏览器能力与 AI 草稿竞态、serve 用户隔离、更新安装哈希绑定。
- P3：均线等值文案、Copilot 额度文案、模型选择器键盘、ECharts 5.5.1 维护（CVE 路径未命中）随相关轮次处理。
- 每批回报必须标明验证提交、实际入口、反例覆盖与仍为 `NOT_RUN` 的用例；`scripts/test.ps1` 与相关 E2E 必须附结果。

## 11. 2026-12-08 第三轮只读复检整改（基线 1.4.0.6 / `c177560`）

结论 `CHANGES_REQUIRED`。新 P1 为 **S6-3 serve 用户/会话绑定方向错误**（已修复）；新 P2 为更新界面版本竞态与 `.6` 已投放需 `.7`。P1-04/P1-08 源码已修；P1-01、P1-02、P1-05、P1-06、P1-07、P1-09 仍有残余缺口。

### 11.1 已完成的 1.4.0.7（已发布）

- `6a93fb4`：S6.1 serve 按**客户端方向** TCP 行解析连接 owner PID，再比对当前用户 SID/session；独立 PowerShell 客户端进程测试覆盖 owner≠服务进程、无行/死 PID/非环回 fail closed。
- `210a5ba`：W4 网页端——更新目标展示 A 与 `prepare_update` 返回 B 不一致时停止并重新确认（检查前/安装前两个窗口）；模型设置不再自动查询额度，改为显式「查询额度」；研报工作台/AI 解读统一外发范围文案。
- `14314e6`：额度查询期间保存/切换/删除档案会丢弃旧响应，按钮按在途请求保持禁用。
- `86f973b`：CHANGELOG 补齐 1.4.0.7 条目。
- 验证：`scripts/test.ps1` **TEST_OK**（419 Rust passed/1 ignored、118 node）、clippy 0；release smoke `VERSION_INFO_OK 1.4.0.7`、serve 两种拒绝、令牌 API、罗盘三态、`SMOKE_OK`。
- 发布：构建 `86f973b`，`Shisui-Setup-1.4.0.7.exe` **25,477,526B** SHA256 `34c7e341947b89766c5eb7114bfcd13dad2e5cc988aea35693c59959b070fe1e`；`latest.json` version 1.4.0.7、SHA/size 一致、签名 128 hex、`build_source_commit=86f973b`；push `a30314c..86f973b`（四段无 tag）。

### 11.1.1 已发布的 1.4.0.8（2026-12-11）

- `4ac306b`：演示端持仓保存在 Web Lock 内等待跨渲染进程 `localStorage` 可见，修复双标签页丢写入；`file://` 与静态 HTTP 真实双标签页各 5/5 通过。
- 验证：`scripts/test.ps1` **TEST_OK**（447 Rust passed/1 ignored、132 node）、clippy 0；release smoke `VERSION_INFO_OK 1.4.0.8`、serve 两种拒绝、罗盘三态、`SMOKE_OK`。
- 发布：构建 `75e6988`，`Shisui-Setup-1.4.0.8.exe` **25,500,790B** SHA256 `2c9d5737fee027168a15cd7279f9e8122c65bc447715bc7d2a2d393967c69120`；`latest.json` version 1.4.0.8、SHA/size 一致、签名 128 hex、`build_source_commit=75e6988`；push main（四段无 tag；发布产物绑定 `75e6988`）。
- 仍开：`docs/acceptance/shisui/s7-s9-remediation/report.md` 第 5 节其余真实入口 `NOT_RUN`，1.5.0 前继续门禁。

### 11.2 剩余 P1 与批次（2026-12-11 回填）

| ID | 残余缺口 | 批次 | 状态 |
| --- | --- | --- | --- |
| P1-01 | 两个 serve 可共用同一显式 `--data-dir` 并发写；演示端 localStorage CAS 的读-哈希-写仍有跨标签页窗口 | S7a 软件 + S7b 网页 | 代码+反例测试完成（`dd14278`、`12ee09b`、`30742b0`）；演示端跨渲染进程存储屏障 `4ac306b`，`file://` 与静态 HTTP 各 5/5 通过；serve 真实入口 `NOT_RUN` |
| P1-02 | 预览只按最近 2 个保留；当前批次在新截图连续失败后会被后续失败批次淘汰 | S7a 软件（引用保留契约）+ S7b 网页（传当前路径） | 代码+反例测试完成（`c2e0727`、`12ee09b`）；真实入口 `NOT_RUN` |
| P1-05 | 普通读取按自然日命中缓存，盘前/盘中不完整序列会留一整天；主源单行“非空即止”挡住更长历史备源 | S8 | 代码+反例测试完成（`3c7d77d`）；真实入口 `NOT_RUN` |
| P1-06 | 旧 Pack 已折叠的同日国债冲突仍被当作有效值；需版本/来源识别，不能只靠新建时检测 | S8 | 代码+反例测试完成（`cafa9bf`）；真实入口 `NOT_RUN` |
| P1-07 | ERP 取较早共同日仍标 Available；PE/股息/国债数值域未完整拒绝 | S9 | 代码+反例测试完成（`97e4164`）；真实入口 `NOT_RUN` |
| P1-09 | `eval_date`/`as_of` 仍取供应商末行；不完整历史序列只写 gap，未进入阻断/截止语义 | S9 | 代码+反例测试完成（`97e4164`）；真实入口 `NOT_RUN` |

> 状态口径：**“代码+反例测试完成”不等于缺口关闭**。§11.3 要求的真实入口验证尚未执行，
> 逐项 `NOT_RUN` 清单见 `docs/acceptance/shisui/s7-s9-remediation/report.md` 第 3、5 节。

### 11.3 顺序与门禁

1. **S7a**（软件）：serve 数据目录单实例锁 + `pick_image` 引用保留契约与测试。**已完成**（`dd14278`、`c2e0727`）。
2. **S7b**（网页）：演示端跨标签页 `navigator.locks` 串行化保存；锁内等待跨渲染进程存储可见（`4ac306b`）；`pick_image` 传入 `state.ocr.path`。**已完成，`file://` 与静态 HTTP 各 5/5 通过**（`12ee09b`）。
3. **S8**（软件）：P1-05 缓存/目标日/最小历史 + P1-06 旧 Pack 冲突识别。**已完成**（`3c7d77d`、`cafa9bf`）。
4. **S9**（软件）：P1-07 ERP 时效/数值域 + P1-09 独立评估截止/历史完整性。**已完成**（`97e4164`）。
5. S7–S9 全绿后再进 **1.5.0 上证50**；未清空前不启动新功能轮。每批同样要求独立提交、反例测试、真实入口验证与 `NOT_RUN` 明示。
   **当时状态（S7–S9 完成时，2026-12-11 记录）：四批的独立提交与反例测试已完成（`scripts/test.ps1` TEST_OK，Rust 419→447、node 125→132）；P1-01 演示端双标签页已实测通过，其余真实入口仍为 `NOT_RUN`，因此 1.5.0 暂不启动。该状态已被后续 1.5.0（2026-12-13）与 1.5.0.1（2026-12-14）发布更新，见 §13。**

## 12. 2026-12-14 架构优化任务（评审后，逐步执行）

> 来源：2026-12-14 对开发方式的评审（单 `dispatch` 双宿主、`--serve` 纵深安全、IIFE 双导出、三会话分工为既定优点）。
> 原则：**不引入前端框架/构建链（React/Vue/Vite/Webpack）；不更换 SQLite；不做大拆分与跨平台**；每项独立提交、门禁通过后进入下一步。

### T1. 前后端契约静态互检（已完成 2026-12-14）

- 新增 `tests/contract-sync.test.js` + `tests/contract-allowlist.json`：扫描 `src/` 的 `inv("...")`、`commands.rs` 的 `dispatch` 分支（含 `|` 分组）、`wrapper!` 列表、`generate_handler!` 与 `web-adapter.js` 的 demo 分支，断言集合包含关系；并断言 `src/index.html` 的脚本加载顺序。
- allowlist 只允许声明「demo/serve 有意不支持」的命令（桌面专有），不得隐藏拼写错误。
- 验收：故意把一条 `inv("...")` 改成错误命令时测试变红（已验证 2 项失败）；`node --test` 172/172 全绿（2026-12-14 当时口径；2026-12-16 的注册反向闭包与扫描加固见 §13）；不改生产代码。

### T2. `cli.rs` 抽取（已完成 2026-12-14；CLI-01 单测 2026-12-16）

- `src-tauri/src/cli.rs` 集中 `--version-info` / `--serve` / `--report` / `--compass-walkforward` / `--ai-test` / `--quota-test` 的解析与分支；`main()` 只保留 `cli::run_if_headless` 调用与 Tauri 装配（`main.rs` 2,529 → 2,322 行）。
- 报告状态辅助函数（last_run/last_error）随迁到 `cli`，由 `main` 导入，既有调用点与测试路径不变。
- CLI-01：抽取纯函数 `classify_headless_args(&[String]) -> HeadlessInvocation`，`run_if_headless` 只执行分类结果；补 10 个单测（无参数 None、`--version-info` 缺路径 exit 2、全部模式优先级、`skip(1)` 程序名语义、仅未知参数 None），不执行真实 report/AI/quota I/O。
- 验收（2026-12-16）：`cargo check` 0 warning；clippy `--all-targets -- -D warnings` 0；`cargo test --locked` **509 passed / 0 failed / 1 ignored**（较基线 +10）；`scripts/test.ps1 -Smoke` → `TEST_OK`、`SMOKE_OK`（版本 1.5.0.1，`VERSION_INFO_OK`/serve 拒绝与 CAS 冒烟通过）；未改版本号。

### T3. 渲染边界硬规则（已完成 2026-12-16）

- 硬规则：[render-boundary.md](rules/render-boundary.md)（只读展示区 `data-render-readonly` 与表单编辑区 `data-render-form` 物理分离；后台刷新只允许经 `writeReadOnlyHtml` + `ShisuiViewGuard.canRedrawReadOnly` 重绘只读容器，禁止覆盖活动表单；草稿/焦点/选区/滚动/IME 保留；陈旧/不被接受的异步结果不得重绘；离开页面/主题/切换设置分区的存弃约定，与 `confirmLeaveAiDirty` 一致）。
- 落实（独立提交 `0f55655`/`fcf895e`/`9da81d9`/`46a3d5d`/`16057f6`/`a6aade9`）：
  - `view-guard.js` 新增 `canRedrawReadOnly`/`canRedrawEditor`；`app.js` 新增 `writeReadOnlyHtml` 唯一后台只读写入口，真实 DOM 上检查只读标记、表单/可编辑子控件与焦点归属，并保留容器滚动。
  - CONTRACT-03：`computeSignals()` 仅在 `signalGate.accept(req, state.holdingsRev)` 通过时结束 loading 并调用 `refreshSignalReadOnlyViews()`；陈旧/不被接受的响应不改业务状态、不触发重绘；信号刷新只更新总览/持仓只读槽位，不再整页重绘研报/工作台/日报或触碰设置。
  - 持仓：摘要/行/提示/组合审阅/状态拆为只读槽位，搜索工具栏为表单区；`renderHoldings` 路径经 `refreshHoldingsReadOnly` 只写只读槽位；搜索/清空使用实时信号；编辑抽屉（`#overlay > #sheet`）不受刷新影响；关闭取消保持草稿，确认才按显式流程关闭。
  - AI 设置：清单/额度网格只读，`#ai-provider-editor` 为表单区；`refreshAiSettingsReadOnly` 只更新只读清单/计数/额度按钮；`applyAiProvidersState({forceEditor})` 经 `canRedrawEditor` 守卫，`aiDirty` 或活动焦点时默认不重建，仅显式状态重置传 force；`confirmLeaveAiDirty` 取消保持 DOM/草稿，确认放弃 `discardAiDraft` 后强制回显已保存值（含真正清空旧输入）。
  - 纪律（研判→观察清单）：只读 `#discipline-evidence` 与表单 `#discipline-card` 分离；后台刷新不调用 `loadDiscipline`、不覆盖 `#discipline-body`；保存用 `aria-disabled`/`aria-busy` + `disciplineBusy` 守卫（不设原生 `disabled`），成功后按磁盘重读并归还同一 `data-disc` 键焦点。研报工作台 `#research-workbench` 标记为表单区，reports 模式后台刷新直接跳过；行情研判非 checklist 页签仅更新只读摘要/证据槽位。
- 验收（2026-12-16）：`node --check` 通过；Node 全量 `tests/*.test.js` **10 个套件 / 194 项通过**（基线 183；新增 `tests/render-boundary.test.js` 8 项 + `view-guard.test.js` 3 项动态回归）；`scripts/test.ps1 -Smoke` → `TEST_OK`/`SMOKE_OK`、`VERSION_INFO_OK 1.5.1`，Rust 518 + helper 6 = **524 passed / 1 ignored**，7 个安装器自检通过；`scripts/test.ps1` 与 CI 已纳入新套件。
- 浏览器复核（headless Microsoft Edge `159.0.4402.55` / CDP，`file://` demo，1280×720，持仓滚动用 1280×500）：**14/14 checks PASS**，5 张截图与 `browser-evidence.json` 归档在 `docs/acceptance/shisui/render-boundary-2026-12-16/`；报告：[report.md](acceptance/shisui/render-boundary-2026-12-16/report.md)。验证覆盖：持仓编辑草稿/焦点/选区/滚动与关闭确认取消/确认；AI 草稿/焦点/选区/滚动/取消保留/确认真正回滚；纪律保存中只读刷新不改按钮/DOM/焦点、完成后同键焦点与存储更新；研报工作台 textarea 在 computeSignals/行情刷新后保持同一节点、草稿/选区/滚动与 CDP IME 组合态。**用户复核（2026-12-16）：已查看验收报告与 5 张截图，确认三处表单的草稿、焦点与选区保持符合预期。**
- 范围与边界：无前端框架/构建链、无版本号变更、未 push/publish/建 tag；真实 Tauri WebView2、浏览器经隔离 `--serve`、真实 OS 输入法候选窗、Tauri 原生 confirm 宿主窗口与真实多标签页/磁盘写盘为 `NOT_RUN`（详见验收报告 §6）。

### T4. 前端拆分 `app.js`（条件触发：1.6.0 后独立 worktree）

- 三批 move-only：`app-state.js`（状态/工具/路由）→ 只读页（overview/compass/report）→ 表单页（holdings/research/settings）。
- 不得与功能轮并行；验收：`node --check` + node 测试 + 深浅两套截图对比，行为不变。

### T5. `core/data.rs` 目录化（已完成，2026-12-16 `d1e1242`）

- 目标结构：`core/data/{mod,http,kline,macro_feeds,cache}.rs`；纯移动 + 可见性调整。
- 验收：`cargo test` / clippy 全绿，`--serve` 冒烟无变化。

### T6. `shisui-core` workspace 评估（条件触发，不排期）

- 触发条件：量化「改一行 `core/` 后 `cargo test` 总耗时（含链接）」；若持续 >2–3 分钟且影响日常开发，再单独设计。
- 只抽纯域（db/data/source_registry/compass/research/financial）；`ocr`/`window_state`/`update`/serve 校验留在壳内；不做 Linux/跨平台 CI（2.0 前不重新评估）。

### 明确不做

- 前端框架与构建链（React/Vue/Vite/Webpack）；数据库替换（SQLite 保留，见 2026-12-14 数据库评审）；大拆分/typed router/代码签名/跨平台。

## 13. 变更记录

- **2026-11-25**：建立本计划；批准 P1b、P1a.1、数据层 2.0（P0 语义 → P1 数据包 → P2 官方源），原 P2 上传/OCR/SSE 顺延；确定 JSONL、无种子市场数据、CSIndex 日线优先、独立数据密钥后置、官方源 spike-first。
- **2026-11-25**：P1b 复核通过（`da231f5` + `0b3d00f`）；确认 `--data-dir` 未隔离行情缓存（P0.1 优先），普通 http demo 状态与 serve 报告卡文案列为 P3。
- **2026-11-25**：新增 P1b.1 收尾与发布节奏；1.3.14.1 在 P0.2 后、1.3.15 在 P1 数据包后。
- **2026-11-25**：P1b.1 复核通过（`fb08648`）；普通 http demo、file demo、serve 卡副标题 14/14 独立通过；`--data-dir` 缓存问题仍由 P0.1 处理（软件端已提交 `0c70bbd`，批次未回报）。
- **2026-11-25**：软件 batch 复核：P0.1/P0.3/P0.5/P1a.1 全部通过；P0.3 `chg20` 修复合入（`3df3d04`，约 20 个交易日窗口的最早有效值），README 10Y 来源同步。
- **2026-11-25**：P0.2 后端 `ebed002` 通过（Option + missing_fields、margin2 缓存、报告“—”）；网页 UI `25d8cbd` 通过（null→“—”、真 0 保留、缺失中文提示）；统一 release build + 组合 serve E2E 6/6。
- **2026-11-25**：P0.4 CI 完成（`c816919`：5 个 web 运行时语法检查 + web-import 测试；`test.ps1` 同步 `update-ui.js`）；数据层 P0 全部完成，开始 1.3.14.1 发布。
- **2026-11-25**：1.3.14.1 发布完成。构建提交 `15a4f56`；SETUP 25,094,083 B，SHA256 `b6beb44a014c6d36fa34329132b63ec8f44b4fb1b80ea7be13ed93bdeb75e983`；本机更新源 `latest.json` 已指向 1.3.14.1 并签名；运行期 `get_app_status.version=1.3.14.1`；push `main`（未建 tag）。
- **2026-11-25**：2.0 方向评审通过：**小步发布，最后再标 2.0.0**；数据层 1.3.15 → ETF 罗盘 1.4.0 → 上证50 1.5.0 → 沪深300/自动化 1.6.0 → 纳指 1.7.0 → 2.0.0 完成度里程碑。1.4.0 只做 ETF；个股 1.5.0；不统一评分、不做交易指令、不承诺收益；先数据就绪矩阵/复权口径/walk-forward 回测，再写罗盘；决策日志与术语表列入后续清单。
- **2026-11-25**：1.7.0 扩为海外域（标普500 + 纳指100 + 美债/汇率/QDII 溢价），1.8.0 新增黄金配置域（国内黄金ETF + SGE Au99.99 + 实际利率/美元/通胀/溢价，独立框架）。标普/纳指展示重叠不合并评分；海外指数估值未获许可则只做水平/趋势 + QDII 溢价并标 missing；黄金不用 PE/股息/质量，不进入股票罗盘。
- **2026-12-16（v1.5.2 发布完成，1.5.x 小版本，不占用 1.6.0）**：发布准备提交 `988561e612fcbe5cd24197f512f7129b2ad0ba96`（`chore(release): prepare 1.5.2`，修复 setup.nsi UTF-8 BOM 后 amended）；`scripts/test.ps1 -Smoke`（准备阶段）`TEST_OK`/`SMOKE_OK`、`VERSION_INFO_OK 1.5.2`、Rust 541 passed/1 ignored、Node 10 套件/195 项、7 个安装器自检与 `NO_HIDDEN_POWERSHELL_OK`；`main` 由 `2adaeae` push 至 `988561e`，CI run `49804402120` **success**。`installer/build_release.ps1` 构建成功（`source_clean=True`、`ARCHIVE_CHECK=OK`、`RELEASE_OK`）：`dist/Shisui-Setup-1.5.2.exe` 27,482,675 B，SHA-256 `55c4ea0f2da34f1f61c196fd75208f5a50886ea7a3ac5d9961f3a0100537ea0e`；清单 `dist/build-manifest-1.5.2.json`（payload `Shisui.exe` SHA-256 `fc84830f499ed5291314435a9c04bbb57f7a13ce5ea247a934f395852b7b24b4`，helper `shisui-setup-helper.exe` SHA-256 `22240944fb6e6793f9df80e06b874d87f5514725c5d4a25105ef0a9127fc515b`）；7z 解包核对内嵌主程序/helper SHA-256 与清单一致，安装包 FileVersion/ProductVersion=`1.5.2.0`，内嵌主程序/helper 版本 `1.5.2`；release exe 对 `scripts/smoke_release.ps1` 输出 `SMOKE_OK`。发布前保险演练与回退见上条及验收报告。隔离 `-DistDir` 执行 `installer/publish_update.ps1 -ExpectedCommit 988561e...` 发布本地更新源成功：`%APPDATA%\ashare-quant\updates\latest.json` 为 version=1.5.2、file=`Shisui-Setup-1.5.2.exe`、sha256=`55c4...`、setup_size=27482675、build_source_commit=`988561e...`，notes 为可读中文更新说明；更新包副本哈希匹配，openssl 使用 `src-tauri/update_signing_pub.hex` 独立 Ed25519 验签成功（`Signature Verified Successfully`）；latest.json SHA-256 `5e255025e76d826b11d077505db49fef10e0ba4616df1065db13f590bbead40b`。已创建并推送 annotated tag `v1.5.2`（对象 `88438c63501285008c109a78d61881497b6310f1` → 提交 `988561e...`），`gh release create v1.5.2 --verify-tag ... --latest` 发布 GitHub Release `https://github.com/xiu-xinba/shisui/releases/tag/v1.5.2`（Latest），title「拾穗 v1.5.2 · 沪深300 研究数据与 PIT 财报」，上传 asset `Shisui-Setup-1.5.2.exe` 27,482,675 B，API digest/sha256 与重新下载复算一致。原 1.6.0 路线图未完成，§8 11 项全部保持 `[ ]`，历史 NOT_RUN/欠账保持未清；本轮不补做欠账。验收见 [v1.5.2 发布验收](acceptance/shisui/1.5.2-2026-12-16/report.md)。
- **2026-11-26**：GPT 只读检验（基线 `1064b9c`）评审：P1 H1–H8 全部成立，列为发布阻断；Audit A（持仓版本/OCR 批次）→ Audit B（缺失数据/spread20/日报目标日）→ Audit C（研报校验/路径/升级任务）→ P1.4–P1.7；建议先发 1.3.14.2 hotfix，再发 1.3.15。P2 高优先项（重复持仓、来源/回退标签、raw 元数据、成本口径、财报版本、研报范围、ETF 时效、AI 外发/连接校验、更新哈希绑定、CI 交付链）纳入门槛；P3 条件处理。2.0 路线不变。
- **2026-12-05**：GPT 只读复检（基线 1.4.0.1 / `0d41deb`，40 提交）：P1-01..09 成立；1.4.0.1 演示罗盘串指数为回归；批次 W1/S1 → 1.4.0.2，S2 → 1.4.0.3，S3–S6 顺序；1.5.0 前清空 P1。P2 按域、P3 条件。
- **2026-12-08**：第三轮只读复检（基线 1.4.0.6 / `c177560`）`CHANGES_REQUIRED`：S6-3 serve 身份方向错误（`6a93fb4` 修复）、更新版本竞态（W4 `210a5ba`）、额度自动查询/外发文案（W4）、额度在途竞态（`14314e6`）；1.4.0.7 已构建发布（`86f973b`，SETUP 25,477,526B SHA256 `34c7e341…`，push main，四段无 tag）。剩余 P1-01/02/05/06/07/09 按 **S7a/S7b → S8 → S9** 继续，清空后再进 1.5.0。
- **2026-12-11**：S7a/S7b/S8/S9 四批与两轮复检修复完成并本地合并；`scripts/test.ps1` TEST_OK（Rust 419→447 passed/1 ignored、node 125→132）；初版 1.4.0.8 本地构建（`9edf5e9`，SETUP 25,496,258B）因演示端跨标签页 CAS 仍存在窗口而未对外发布；随后合入 `4ac306b` / `75e6988` 补齐跨渲染进程存储屏障并通过 5/5 双标签页实测，最终于 `75e6988` 重新构建并发布 `1.4.0.8`（见 §11.1.1，`latest.json` 已指向 `1.4.0.8`）。**P1-01/02/05/06/07/09 的其余真实入口验证仍为 `NOT_RUN`**，缺口未关闭，1.5.0 暂不启动（以上为 2026-12-11 当时状态；后续 1.5.0 与 1.5.0.1 已分别于 2026-12-13、2026-12-14 发布）；验收记录见 `docs/acceptance/shisui/s7-s9-remediation/report.md`。
- **2026-12-11（后续）**：版本号经 `1.4.0.9`（设置页宽屏居中）推进至当前开发基线 `1.4.0.10`（设置页分组导航与卡片工作区），并在此基线上于 `feat/audit-remediation-polish` 分支开展安全加固、前后端并发/口径对齐、视觉打磨与 CI/安装器自检加固（本地未发布安装产物，版本保持 `1.4.0.10`）。
- **2026-12-14**：1.5.0.1 发布：`8643e12`（CHANGELOG/setup.nsi 回退值/version.4th 1→1），SETUP 26,432,093 B，SHA256 `ca73013979557d785beafe13f48ba422f6d7ab6606d06310d5c18d3d014ae9a4`；门禁 TEST_OK（Rust 499/165 node）、release smoke SMOKE_OK；本地更新源已签名并独立验证；`main`/tag `v1.5.0.1` 已推，GitHub Release `v1.5.0.1`（Latest），CI run 49260413170 成功。
- **2026-12-14**：数据库选型评审结论：保留 SQLite（`rusqlite` bundled），不把 DuckDB/Parquet 引入运行时；已核实 SQL 全参数绑定（`params![]`）、`WAL`/`synchronous=NORMAL`/`foreign_keys=ON`/`busy_timeout=5000`；`financial_fetch.rs:334` 小修补与 Windows CI 复核列为后续。
- **2026-12-14**：建立 §12 架构优化任务（T1 契约互检、T2 `cli.rs` 抽取为优先；T4 前端拆分/T5 `data.rs` 目录化为条件重构；T6 评估不排期）；明确不做前端框架/构建链与数据库替换。
- **2026-12-14**：仓库体积清理：删除可重新生成的构建产物与一次性诊断目录（`src-tauri/target/`、根 `target/`、`src-tauri/target/ci-diag/`）及旧安装包副本；保留 `dist/archive` 与源码/文档。
- **2026-12-16**：DATA-01 修复：`Cached.active_source` + `DataOrigin::Sqlite`；route-aware 缓存入口不回写 SQLite 降级结果；7 个数据入口与 K 线统一保留 `stale`；前端 `sqlite` origin 标签与本地库降级文案；回归测试 3 项（cargo test 512 passed / 1 ignored，`scripts/test.ps1 -Smoke` TEST_OK / SMOKE_OK）。
- **2026-12-16**：TEST-04：新增 `scripts/check_cargo_profile_guards.ps1` 断言四个 Cargo profile 块 `debug=false`，接入 `scripts/test.ps1` 与 CI；在隔离副本验证缺 `profile.dev.package.ring`、`profile.test.package.libsqlite3-sys` 缺失/`debug=true` 均退出 1，当前 Cargo.toml 输出 `CARGO_PROFILE_GUARDS_OK`；全量门禁 TEST_OK / SMOKE_OK。
- **2026-12-16**：CONTRACT-02 修复：注释/字符串/模板/正则感知的 JS 扫描、动态 invocation 报错与两处显式转发白名单、Rust 注释剥离、括号配对对象键解析、index.html 内联脚本扫描；新增 5 测（contract 16 passed）；全量门禁 TEST_OK / SMOKE_OK；参数/返回结构契约登记待办。
- **2026-12-16**：TEST-01 修复：`contract-sync.test.js` 重构为纯 `analyzeContract` + 真实快照；新增 `frontend ⊆ registered`、`wrapper ⊆ registered`、allowlist 过期校验与内存变异（删注册/假调用）；`contract-allowlist.json` 新增两个空 allowlist；`node --test tests/contract-sync.test.js` 11 passed；全量门禁 TEST_OK / SMOKE_OK。
- **2026-12-16**：CONTRACT-01 修复：`ai-providers-model.js` 新增 `draftFromProvider`/`discardDraft`；`app.js` 的 `confirmLeaveAiDirty` 确认放弃时调用唯一 `discardAiDraft()` 并重绘当前 AI 设置页，移除 `renderAiPackagePanel` 的无条件 `aiDirty=false`；新增 2 个 Node 纯模型测试（13 passed in file，全量 Node 待汇总）；全量门禁 TEST_OK / SMOKE_OK。
- **2026-12-16**：DATA-05 修复：`CURRENT_SCHEMA_VERSION=2`；`VACUUM INTO` 一致备份失败即中止；单事务 v1→v2 迁移（同期间取最新披露版本、canonical report_type、旧 `disclosed_at==period_end` 置空、重建索引、幂等/`DATABASE_SCHEMA_TOO_NEW`）；整行 UPSERT + Pack 导入同键覆盖、去 COALESCE；在线四表不完整不落库；新增 8 个 db 测试 + 1 个 partial 测试；隔离真实库副本演练（新程序迁移/旧 1.5.0.1 只读/旧 SQL 写入失败/备份回滚）记入 `docs/acceptance/shisui/repair-batch-2026-12-16/report.md`；全量 cargo test 524 passed / 1 ignored，TEST_OK / SMOKE_OK。
- **2026-12-16**：DATA-04 修复：Pack `StockFinancials` 缺/非法/早于报告期的 `disclosed_at` 整包拒绝、移除期末回填；在线与 DB 降级统一 `filter_as_of(eval_date,false)` 后取 `latest_report`/metrics；新增 2 测（含固定 eval 注入）；全量 cargo test 518 passed / 1 ignored，TEST_OK / SMOKE_OK。
- **2026-12-16**：DATA-03 修复：新增 `valuation_scissors_from_series`/`valuation_scissors_detail_from_series` 复用 `pe_assess`，两指数须同日且同为 Available；移除 data.rs `latest_pe_point` 与 real_data.rs 旧 `latest_pe` 旁路；回归测试覆盖 -1 哨兵/日期不同/过期/样本不足/缺失（cargo test 516 passed / 1 ignored，TEST_OK / SMOKE_OK）。
- **2026-12-16**：DATA-02 修复：`compute_multi_period_quality` 先按 `period` 仅保留 `-12-31` 年报再取最近 5 期；中报/季报不进入累计 OE、ROE 统计、连续 ROE 与分红连续性；仅有季报返回 `NO_ANNUAL_REPORTS_AS_OF`；回归测试 2 项；全量门禁后 cargo test 515 passed / 1 ignored，TEST_OK / SMOKE_OK。
- **2026-12-16**：DATA-06 修复：注册表移除 `cnindex` PE/PB/股息、`chinabond`、`cninfo` 不可执行占位源；`CircuitBreaker` 按 `(DatasetId, source)` 隔离；`pack_cmd` 健康检查传 dataset；新增按数据集熔断隔离与全数据集源名单 golden 测试（cargo test 513 passed / 1 ignored，TEST_OK / SMOKE_OK）。
- **2026-12-16**：DOC-01 文档收尾：README 测试清单改为引用 `scripts/test.ps1` 的 `$nodeCheckFiles`/`$nodeTestFiles`（当前 11 个语法检查、9 个 Node 套件，含 `contract-sync`），并补 Cargo profile 守卫说明；PLAN 顶部更新至 2026-12-16，§0 区分 1.5.0.1 发布当时基线与当前本地未 push 的 main，§11.3/§13 的“1.5.0 暂不启动/缺口未关闭”标注为 2026-12-11 历史状态；新增 `docs/acceptance/shisui/1.5.0.1/report.md` 归档可复核的发布事实与 NOT_RUN；更新 `docs/acceptance/shisui/repair-batch-2026-12-16/report.md` 为本轮实施/验证总览（Rust 524 passed / 1 ignored、Node 183 passed、TEST_OK / SMOKE_OK；真实 APPDATA、桌面壳/安装器、在线源、真实 UI 仍 NOT_RUN）。本轮仅文档改动，不改版本号，未 push/publish、未建 tag/Release。
- **2026-12-16**：原生安装/更新链去隐藏 PowerShell（用户确认版号 **1.5.1.0**，授权推送和发布）：新增 GUI 子系统的 Rust helper `shisui-setup-helper.exe`（`update-agent` + `task-migrate`/`check-install-conflict`/`write-pending`/`retire-old-uninstaller`/`uninstall-manifest`/`process-exists`），删除 5 个运行时 `.ps1` 并把 `update.rs` 与 `setup.nsi` 全部调用切到原生助手；保留独占创建、暂存副本重哈希、只读共享锁、冻结版本/SHA、版本回读与日志/结果语义。新增 `scripts/check_no_hidden_powershell.ps1` 静态守卫并接入测试/CI。全量门禁 524 passed / 1 ignored（应用 518 + helper 6）、Node 183 passed（9 套件）、7 项安装器自检与 `TEST_OK`/`SMOKE_OK`；隔离发布构建通过（见验收报告）。首次从旧版本升级仍由旧版自带 PowerShell 助手完成；真实 HIPS 弹窗复测、真实安装器原位升级/卸载、真实在线更新源端到端仍为 NOT_RUN。
- **2026-12-16（1.5.1 发布完成）**：发布提交 `003b1f0`（`chore(release): prepare 1.5.1.0 (v1.5.1)`，工作区干净）；`dist\Shisui-Setup-1.5.0.2` 之后新增 `Shisui-Setup-1.5.1.exe` 27,347,309 B，SHA-256 `0e803cb0d3ee116631e77b4eb6782af9a756e46ae916ac99677f2cd4ed456793`，清单 `build-manifest-1.5.1.json`（payload exe SHA-256 `fcc3855b603730d481c4913d3b75a3f6f1da9a0220eb01e6d56064650d6be990`、helper SHA-256 `7587cf378616d680327357faf9f06eac550c8f285ac316e646008d8eef115922`、`ARCHIVE_CHECK=OK`）。`main` 已推送、annotated tag `v1.5.1` 已推送、GitHub Release `v1.5.1`（Latest）已发布并上传安装包；本机 `%APPDATA%\ashare-quant\updates\latest.json` 已签名切换至 1.5.1；CI run `49755961943` 成功；发布记录 `7e71b3a` 与 docs push CI run `49757440696` 均成功。真实 HIPS 告警方面，用户发布后报告“刚刚更新了，本次未弹出报警”并确认 GitHub Release 为 `v1.5.1`（登记为真实环境用户实测反馈，未提供安全软件日志/更新入口）；真实安装器 `/S` 逐步证据、首次旧版助手转换具体证据、第二用户等仍为 NOT_RUN。
- **2026-12-16（T3 渲染边界，未改版本/未 push）**：新增 `docs/rules/render-boundary.md` 硬规则并完成 CONTRACT-03 与三处表单边界：`computeSignals` 仅在被接受时刷新只读槽位，陈旧结果不再重绘当前页；持仓只读槽位与编辑抽屉、AI 只读清单与编辑区、纪律只读证据与确认表单、研报工作台 textarea 均不再被后台刷新覆盖；AI 取消/确认放弃保持与回滚、纪律保存后同键焦点归还通过浏览器复核。提交 `0f55655`/`fcf895e`/`9da81d9`/`46a3d5d`/`16057f6`/`a6aade9` + 文档/门禁提交；Node 10 套件 194 项、Rust 524 passed/1 ignored、`TEST_OK`/`SMOKE_OK`；Edge CDP 14/14 checks、5 张截图，见 `docs/acceptance/shisui/render-boundary-2026-12-16/report.md`。真实 WebView2、`--serve` 浏览器、OS 输入法与宿主原生 confirm 为 NOT_RUN；1.6.0 规格与数据源 spike 计划已获用户确认（2026-12-16，Q1–Q8 按推荐方案，[plan](superpowers/plans/2026-12-16-1.6.0-hs300-automation-pit-plan.md)）。步骤 0：T3 本地 10 提交已 push `origin/main`（`ed6c99e..2adaeae`），CI run `49779875632` success（含 render-boundary 套件）。

- **2026-12-16（1.6.0 实现，版本保持 1.5.1/功能提交未 push/未发布）**：T5 纯移动 `core/data.rs → core/data/{mod,http,cache,kline,macro_feeds}.rs`（`d1e1242`）；schema v3（`stock_financials_versions` + 6 张研究表、`VACUUM INTO shisui.db.pre-v3.bak` 备份/失败中止/幂等/`PIT_PARTIAL_RESTATEMENTS_BEFORE_V3`，`b9bd164`）；CSIndex 当前成份/权重 `.xls` + 手动 CSV 调整 PIT 校验及 SSE 官方份额精确字符串/相邻交易日/同日净值估算（`51db200`）；东财 `fqt=1` 个股前复权日线 + HS300 成分等权 MA200（≥200 样本，partial/missing 不填 0，`5f6a9a8`）；opt-in 巨潮公告元数据（CST/去重/元数据哈希，不抓 PDF，`3acce7c`/`aa75a91`）；只读证据构建与同步编排（`7a7dd1c`）；Pack 新数据集导入与财报版本写入（`303e822`）；`--sync-research`/`--import-constituents`/`--report` 追加只读研究段（`517c93c`）；`get_hs300_research`/`sync_research_data` 全链路注册、研判页「沪深300研究」只读页签与 demo/serve 明确缺失/演示状态（`cf94c97`）；清理 clippy（`fa7b124`）。最终 `scripts/test.ps1 -Smoke` 通过 `TEST_OK`/`SMOKE_OK`：Rust 535 + helper 6 = **541 passed / 1 ignored**、Node **10 套件 / 195 项**；隔离 live 验证 CSIndex 300/300（cons 2026-12-16、weights 2026-11-30）、SSE 510300 9 条（最新 2026-12-15，对 12-16 stale）、手动 CSV 2 只 + 广度 available、opt-in 公告 30 条；serve API 与 headless Edge 7/7 + 2 截图，详见[验收报告](acceptance/shisui/1.6.0-2026-12-16/report.md)。08:45 任务、Tushare/SZSE/PDF 解析列为后续项；T4 留 1.6.0 后独立 worktree、T6 不排期。用户决定不占 1.6.0 版本号，按 1.5.2 小版本发布（见下）。

- **2026-12-16（1.5.2 发布准备与发布前迁移演练，待发布）**：用户决定将 T3 + 研究数据增量按 1.5.x 小版本发布为 **1.5.2**，不占用/不宣称完成 1.6.0 路线图。版本文件：Cargo/tauri=`1.5.2`、`installer/version.4th=0`、安装器/PE 四段=`1.5.2.0`、包 `Shisui-Setup-1.5.2.exe`、tag `v1.5.2`（发布准备提交与最终发布事实/哈希/CI 见后续条目或验收报告）。发布前保险演练：只读复制真实 `%APPDATA%\ashare-quant\shisui.db` 到隔离目录（源 SHA-256 `65d4fb26305f51af21e78add4836e88a6a92e23fd61b93c14e9dc0fb90fa633a`，演练前后未变；原库未触碰），以新代码打开副本迁移：`schema_migrations` 由 `[1,2]` 升为 `[1,2,3]`，`PRAGMA integrity_check=ok`；既有表行数保持（`index_daily` 8097、`index_valuation` 535、`macro_series` 1724、`etf_daily_nav` 7232、`stock_financials` 0、`portfolio_ledger` 0、`sync_watermark` 17），新表均为 0；生成 `shisui.db.pre-v3.bak`（2,240,512 B，SHA-256 `67bd88d6c24421dd0602b069c4e554022eccd73ee8a355925ea8befd20c77119`，integrity_check=ok，schema max=2）并复制恢复验证可用。详见[1.5.2 发布验收](acceptance/shisui/1.5.2-2026-12-16/report.md)。
- **2026-12-16 前序版本欠账核对（保持未完成/未勾销）**：① 原 §6/§7.2 的 1.5.0「上证50 研究卡」未交付（1.5.0 实为投资内核 v2），§8 对应项仍未勾选（核对时 PLAN:288）；② §8 防遗忘清单 11 项全部仍为 `[ ]`：2.0 研究 spike、1.4.0 罗盘回测报告、1.5.0 上证50 卡、1.6.0 条目、1.7.0、1.8.0、2.0.0、术语表、决策日志导出/复盘提醒、数据健康页在罗盘页可见、暂不做清单；③ 历史验收 NOT_RUN 未清：s7-s9（第二 Windows 用户/真实 NSIS/UAC/桌面壳/真实在线源等）、repair-batch（真实 UI 三入口点击等）、native-update-chain（真实 /S 与 /UPDATEVIEW 逐步证据、原位升级卸载、首次旧版转换具体证据、SmartScreen、降级演练）、render-boundary（真实 Tauri/WebView2、真实 OS IME、真实 --serve 交互、多标签页落盘）、研究数据增量（全量 300 股联机广度、真实用户库 v2→v3 迁移、真实 16:10 任务等；发布前仅隔离副本演练）；④ 数据层 2.0 §2 的 P2/P3 未正式收口验收；`recover/qoder-floating-ui` 分支仍未评审未合并；T4 待后续、T6 不排期。本轮不补做欠账。

- **2026-12-16 前序欠账账本（文档核对，独立提交 `docs(backlog)`）**：新增[前序版本欠账账本](acceptance/shisui/backlog-ledger-2026-12-16/report.md)（基线 `main=2ce3502`，v1.5.2 发布后），对 1.5 前路线图/数据层 2.0 P2/P3、s7-s9 与首轮审查 P2/P3、attempt-08..16、UI evidence-ledger、render-boundary、repair-batch、native-update-chain、recover 分支与第二用户逐项核实：共 **92** 行 = **已覆盖 35 / 仍开放 48 / 明确不做 9 / 无法确认 0**（A 26: 7/16/3/0；B 38: 21/15/2/0；C 24: 7/15/2/0；D 4: 0/2/2/0；含用户实测、2026-12-16 拍板、本机补测与 2026-12-17 补充轮更新）。记录确认已覆盖但 PLAN 未勾的项（决策日志导出 JSON、罗盘数据健康条与 pack 状态、raw 归档成对元数据、成本口径、研报 scope 校验、AI 外发/连接/草稿、更新哈希绑定、日历未覆盖年份等），并保留真实入口缺口（安装/更新/卸载实机矩阵、真实桌面/IME/DPI/第二用户、真实 OCR/计划任务/报告、旧 Pack/缓存/ERP/PIT 真实入口、重复证券末行覆盖、reconcile/官方源/基金持仓/pack hash/定时 ETL 等）。优先建议：①隔离 VM 补真实安装/更新/回滚矩阵；②数据层 P2/P3 收口；③本机可做的数据正确性入口补测（连接上限/头慢、5/4 缓存双入口、旧 Pack、供应商故障注入）；④桌面 E2E 组；⑤轻量文档/产品决策（上证50 研究卡、术语表、复盘提醒、ECharts、旧版本不追溯等）。需用户拍板事项与全部 92 行证据见账本；§8 仍全部 `[ ]`，本轮不补做欠账。本条与独立 `docs(backlog)` 提交只改文档，不改代码/版本/1.5.2 产物。

- **2026-12-16（用户实测 1.5.1→1.5.2 升级成功：原生 update-agent + /UPDATEVIEW + 真实库 v2→v3）**：用户从 1.5.1 桌面版应用内升级到 1.5.2 完成、使用暂无异常；总部署只读核对（未修改文件）：注册表卸载项 `DisplayVersion=1.5.2.0`、`InstallLocation=E:\Shisui`；`update.log` 21:35 显示 `update-agent started app_pid=26244 target=1.5.2` → 等待旧进程退出 → staged installer `sha256=55c4ea0f2da34f1f61c196fd75208f5a50886ea7a3ac5d9961f3a0100537ea0e` → `/UPDATEVIEW` + `/D=E:\Shisui` → `installer exited code=Some(0)` → `installed FileVersion=1.5.2.0` → `runtime reported version=1.5.2` → success/restart；`update_result.json` `status=success`/`version=1.5.2`；真实库 `shisui.db` 只读 immutable：`integrity_check=ok`、`schema_migrations=[1,2,3]`、既有行数保持（`index_daily` 8098、`index_valuation` 535、`macro_series` 1725、`etf_daily_nav` 7232、`sync_watermark` 17；新研究表 0 行），`shisui.db.pre-v3.bak` 存在、`integrity_check=ok`、max migration=2。账本 C-16（原生 update-agent 全链 + 真实 `/UPDATEVIEW` 原位升级）与 C-23（真实用户库 v2→v3 自动迁移）改为**已覆盖（用户实测）**；统计重算为 **92 行：已覆盖 29 / 仍开放 60 / 明确不做 2 / 无法确认 1**（A 26: 7/19/0/0；B 38: 17/20/0/1；C 24: 5/19/0/0；D 4: 0/2/2/0）。边界：仅单次实机、无更新窗口逐步截图；`/S` 静默、卸载、失败回滚/真实降级、第二用户、DPI/非 UTC+8 仍为 NOT_RUN；§8 仍全部 `[ ]`。证据见[1.5.2 验收补记](acceptance/shisui/1.5.2-2026-12-16/report.md)与[欠账账本](acceptance/shisui/backlog-ledger-2026-12-16/report.md)。仅文档提交，不改代码/版本/产物。

- **2026-12-16 用户拍板（前序欠账决策，文档记录）**：① **上证50 研究卡（A-01）**：补做**最小版**，不单独开旧 1.5.0 补丁，列为 **1.6.x 独立批次**：只读个股研究卡（先 50 只名单）、5 类行业模板（银行/保险/券商/周期/消费）、手工/CSV 财报（复用 research/schema v3，现有自动财报抓取仅可选辅助）、质量/估值/风险/缺口卡；不接 Tushare/第三方付费源（另行许可申请）、不评分、不买卖信号；先出小规格、工作量拆解与提交顺序，**待用户确认后再实现**（[规格文档](superpowers/specs/2026-12-16-sse50-research-card-minimal-design.md)）。② **明确不做/冻结**：上传（A-22）、SSE 热刷新（A-23）从 §3 顺延移除并记录理由；P4 可选/通用官方文件采集器（A-21）不做（仅保留已接入定向固定来源）；ECharts 5.5.1（B-36）冻结、不主动升级（安全公告或明确特性需求再立项）；旧 1.2.15/1.3.3/1.4.0.8 入口（C-03/C-04/B-15）不追溯，只验当前 1.5.2+ 的 `/S`、`/UPDATEVIEW`、跨版本原位升级/卸载/回滚；Authenticode 维持明确不做（D-03，Ed25519 清单签名 + SHA-256 + `UPDATE_SIGNING.md`）。③ **保留待办**：术语表与新手解释（A-04）纳入下一批文档/UI 小修；复盘提醒（A-06）保留、低优先、不划不做；浏览模式研报按钮（B-30）口径：依赖本机文件/OCR/研报写盘的按钮在 serve/demo 统一禁用并标「仅桌面版」（与 dispatch unsupported 一致），Tauri 全可用，纳入下一批低风险 UI 小修并补文案/契约测试。④ **执行顺序**：本机可做数据正确性补测优先（真实 `--serve` 锁/连接上限/慢头超时/CSP/拒绝未受检保存、5/4 元缓存双入口、旧 Pack 无标记+国债降级、供应商一侧失败/回退注入、ERP 时效/评估截止/交易日历交叉校验，每项先失败测试/脚本→修复或确认→独立提交→门禁+验收）；随后当前 1.5.2 真实桌面壳 E2E；隔离 VM 矩阵先出复测步骤与判定标准（真实 `/S`、`/UPDATEVIEW`、跨版本原位升级、卸载、失败回滚/降级、v3 备份恢复、第二用户、DPI、非 UTC+8，由用户授权/执行）；300 股全量联机与实时供应商故障留授权网络窗口；`recover/qoder-floating-ui`（D-01）安排只读评审、倾向归档不合并大改，结论先报用户。账本台账同步拍板后统计：**92 行：已覆盖 29 / 仍开放 54 / 明确不做 9 / 无法确认 0**（A 26: 7/16/3/0；B 38: 17/19/2/0；C 24: 5/17/2/0；D 4: 0/2/2/0）。本轮不改版本号、不 push 功能提交、不发布新版本（待用户确认后再定版本与发布）。

- **2026-12-16 本机数据正确性补测 + 浏览模式研报按钮口径（本地功能/测试提交，不 push；上轮决策/规格文档已 push）**：已完成 **B-02** 真实 `--serve` 进程连接上限/慢请求头超时探针（`scripts/smoke_release.ps1` 原始 TCP：72 空闲连接压 64 上限，第 65+ 连接无响应即关闭；半截请求头约 10s 关闭；真实 1.5.2 release 与全量 gate 输出 `SERVE_REAL_CONNECTION_CAP_OK`、`SERVE_REAL_HEADER_TIMEOUT_OK elapsed=10.0s`；本地提交 `6274992`；既有锁/CSP/401/403/拒绝未受检 save/CAS 同次通过）；已完成 **B-05** 旧 Pack 无冲突标记的真实磁盘 manifest fixture（删 Bond10 `conflict_checked`、重写 manifest/current.json SHA-256 后 `pack::load_current` 加载并断言 `pack_bond` 降级；`legacy_pack_without_conflict_marker_loads_and_bond_degrades` 1 passed；本地提交 `81fb0ec` + clippy 修正 `2239de6`；限定为旧 schema 形态 fixture，非历史发行包回收）；已完成 **B-30** 浏览模式研报按钮口径：`researchActionPolicy` 在 serve/demo 对 8 个依赖本机文件/写盘的研报命令统一禁用并标「仅桌面版」、点击守卫、Tauri 全可用，`setBusyButton` 保留禁用态；`node --test tests/research-model.test.js tests/render-boundary.test.js` 51 passed（本地提交 `4803ee1`；仅模型/静态契约，无浏览器截图；`fetch_stock_financials` 不属文件写盘清单）。全量门禁 `powershell -NoProfile -NonInteractive -ExecutionPolicy Bypass -File scripts\test.ps1 -Smoke` → `TEST_OK`（Rust 536 passed/1 ignored + helper 6 passed；Node 197 passed；增强真实进程 smoke 全部通过；clippy 通过）。账本统计更新为 **92 行：已覆盖 32 / 仍开放 51 / 明确不做 9 / 无法确认 0**（B 38: 20/16/2/0）；§8 仍 11 项全部 `[ ]`。本轮**未完成**、如实保留开放/NOT_RUN：B-04 盘前/盘中真实时间入口、B-06/B-07 ERP 时效/评估截止真实或存档数据入口、B-29 日历 vs 生产 K 线交叉校验、C-05 受控代理/真实上游故障注入、C-06 5/4 元短长缓存双入口离线回放（现有函数级测试通过）、B-17 产品语义待拍板；Step2 真实桌面壳 E2E 未执行（全部 NOT_RUN；CUA 仅探测到能力可用，未对真实数据启动应用）；隔离 VM 清单已交付但未执行；300 股联网广度/实时供应商故障、D-01 只读评审仍未执行。证据与复现见[本机补测验收](acceptance/shisui/backlog-local-verification-2026-12-16/report.md)；已 push 文档 `c67acc5`、`59dbd71`（Actions 最新成功 run `49831641417`；较早 `c67acc5` run 被后续 push 取消）；本地功能/测试提交未 push、未发布、未改版本，版本仍 1.5.2。

- **2026-12-17 补充轮（恢复请求：cache-54 / provider-fault / compass-validity / desktop-e2e；本地提交，不 push）**：① **C-06** 已覆盖（限定）：`42e4eea` + `602b983` 增加显式缓存目录变体与报告生产核心注入；离线测试在隔离目录写短缓存 5/长缓存 4，`offline_5_vs_4_quote_cache_replays_into_shared_report_owner` 走真实目录读取并走报告生产装配写出 `5.000 | 3.000 | 100 | +66.7%`、不出现 4 元回退；真实 `--serve get_quote_snapshot` 冒烟输出 `SERVE_QUOTE_SHORT_CACHE_5_OK`。边界：`--report` 外部进程/网络 `fetch_market(true)` 未在离线夹具启动，以固定快照替换前置网络阶段后测真实后段；不触碰真实 APPDATA。② **C-05** 已覆盖（限定）：`b07afd2` 本地 loopback 真实 TCP 上游返回 429/半包/超时/503，真实 ureq + JSON 解析后由生产 `SourceRouter` 验证主备切换、三次失败熔断跳过、全在线失败降级 SQLite stale；不是公网供应商实时故障。③ **B-29** 已覆盖（限定）：`5ddc169` 用真实 `load_year` 将内置 2026 日历落盘隔离目录并经 `TradingCalendar::load_years` 重载，K 线 fixture 缺 2026-03-02/多 2026-02-17 → checked、mismatch_count=2、两日 Unknown；未对生产库实时抓取全量 K 线逐日对照。④ **B-06/B-07**：补充轮复跑 `erp_requires_a_recent_common_date`、`out_of_range_pe_and_dividend_are_rejected`、`assessment_uses_independent_eval_cutoff_and_blocks_incomplete_history` 等既有 fixture 测试通过；真实/存档数据入口与可靠 PIT 历史仍缺，账本保持仍开放。⑤ **Step2 桌面 E2E** 仍全部 NOT_RUN：安装 `E:\Shisui\Shisui.exe` 为 1.5.2（23,738,368 B），已有进程 PID 23616 未动；CUA `listApps` 未列出 Shisui 可见窗口，`getApp` 连接在 120s 超时，未发送任何输入/未改数据。⑥ 附带修复跨午夜测试夹具：`d522d37` 在 HS300 evidence 单测数据库把 v3 `applied_at` 固定为 2026-12-16（不改生产）。全量门禁 `scripts/test.ps1 -Smoke` → **TEST_OK**（Rust 539 passed / 1 ignored + helper 6；Node 197 passed；clippy 通过；smoke 全通过含 `SERVE_QUOTE_SHORT_CACHE_5_OK`）。账本统计更新为 **92 行：已覆盖 35 / 仍开放 48 / 明确不做 9 / 无法确认 0**；§8 仍 11 项全部 `[ ]`。仍开放/NOT_RUN：B-04、B-06、B-07、B-17、Step2 桌面 E2E、隔离 VM 执行、300 股联网广度/实时供应商故障、D-01 只读评审。证据见[本机补测验收](acceptance/shisui/backlog-local-verification-2026-12-16/report.md) §5；版本保持 1.5.2，未 push 功能提交。

- **2026-12-17 第 2 步真实桌面壳 E2E 实机补记（部分 PASS / 多处 NOT_RUN；不 push、不改版本）**：首次 CUA `getApp` 对无窗口态超时后，改用 Windows MCP Snapshot/Screenshot/Click/Type/Shortcut/Clipboard，在真实交互桌面（2560×1440）的已安装 `E:\Shisui\Shisui.exe`（FileVersion/ProductVersion 1.5.2，23,738,368 B，既有 PID 23616）完成安全只读/预览子集：① 从系统托盘溢出区点击「拾穗 · 持仓参谋」恢复真实窗口（标题「拾穗 · 持仓参谋」/Web 内容、侧栏 v1.5.2），初始 Normal 1467×1023 → 最大化 2576×1408 → `win+down` 恢复 Normal → 最小化后窗口隐藏/PID Responding；再次启动 exe 第二进程 exit 0、进程数保持 1、原窗口由单实例机制恢复；测试结束最小化回托盘、PID 23616 Responding=True。② 只读核对计划任务 `Shisui Daily Report` State=Ready、Action=`E:\Shisui\Shisui.exe --report`、NextRunTime 2026-12-17 16:10、LastRunTime 2026-12-16 16:10、LastTaskResult=0；真实 APPDATA reports 中 `report_20261216.md`/`latest.md` 9763 B mtime 2026-12-16 16:10:26、`last_run.txt` OK、共 21 份报告；UI 显示自动任务已开启/最近成功 2026-12-16。③ 设置→关于显示 v1.5.2；点击「检查更新」打开真实「软件更新」模态（步骤 1 检查/2 确认版本/3 校验/4 安装）显示「已是最新版本 当前 v1.5.2」，未下载/安装/重启；真实可用更新安装弹层未重测（用户实测 C-16 另记）。④ 持仓→导入→原生「打开」对话框选择临时 `holdings-preview.tsv`，真实解析预览 `510300 / 测试ETF / 成本3.9 / 份额100`、新增1更新0、解析完成（未合并）；未点击「合并到持仓」，Esc 关闭。⑤ 选择临时合成 PNG 后真实 OCR 约 12s 完成，输出 8 行文本 `510300 测试ETF 100 3.900`，预览行填入代码/名称/成本/份额，状态「待核对 1 行」且「已核对」未勾选；未合并，Esc 关闭。⑥ 剪贴板设置中文 `测试粘贴`，持仓搜索框 Ctrl+V 后 UI value 确认、清空并恢复测试前剪贴板文本。**NOT_RUN/仍开放**：实际确认合并落盘（B-11/C-19）、OCR 失败批次/原图保留/核对后合并（B-08）、打开报告目录/创建关闭迁移任务/立即生成失败降级（B-12/B-13）、全屏 F11/托盘右键退出/原生 IME 组合候选/读屏/AI/研报页真实点击/系统 DPI/非 UTC+8/第二用户与隔离 VM；真实用户持仓/数据未被导入、合并或保存。相关账本行只追加子集证据，状态保持仍开放；统计不变 **92 行 = 已覆盖 35 / 仍开放 48 / 明确不做 9 / 无法确认 0**；§8 仍 11 项 `[ ]`。完整实机记录见 [desktop-e2e-2026-12-17/report.md](acceptance/shisui/desktop-e2e-2026-12-17/report.md) 与本机补测验收 §6；截图/夹具在未跟踪 target/e2e-*（含隐私不提交）。

- **2026-12-17 上证50 最小研究卡（1.6.x 独立批次，本地提交未 push；版本保持 1.5.2）**：用户确认小规格后按 TDD 逐步实现：`70a88ff feat(research): add static SSE50 list and five industry templates`、`a1cf669 feat(research): import manual CSV financials into schema v3`、`9390db8 feat(research): compute SSE50 quality risk valuation and gap cards`、`457b9e8 feat(ui): add readonly SSE50 research tab with desktop-only CSV actions`，以及本验收/文档提交 `test(acceptance): verify SSE50 minimal research card`（§5 第 1 步 `docs(spec)` 已在 `59dbd71`）。静态官方名单：`https://oss-ch.csindex.com.cn/static/html/csindex/public/uploads/file/autofile/cons/000016cons.xls`，2026-12-17 11:15:25 +08:00 下载，HTTP Last-Modified 2026-12-16 14:35:52 GMT，xls SHA-256 `043815df562e8f5b2ee6b1db07fe042767bc2503ec51eeba94f187ae7707ae80`，工作簿 Date=20261216 / 50 行唯一代码名称；随仓库 CSV `docs/reference/sse50-constituents-2026-12-16.csv` SHA-256 `a5a892f9cc054fd6de93c2c9b73683c604a367b40f174c21f070292dadbc70a3`，模板计数 6/3/3/14/4/20（待归类不猜测）。CSV 固定 15 列，dry-run 无写、逐行原因码、版本动作 insert/new_version/update_same_version、PIT 两版本回放、SQLite 触发器中途失败整事务回滚、金额单位归一而股数/每股股利/ROE 不缩放；复用现有 enrich/DB 写入未改旧导入。四卡：质量（3–5 年报、金融模板豁免 OCF/capex 阈值）、估值（仅本地可见事实，30 天过期、缺失「暂无」+原因，不联网）、风险（模板清单，银行资产质量/保险偿付利差/消费需求库存缺失原因）、缺口聚合；输出中性词扫描无禁用交易词。UI/命令：`get_sse50_research` 经 `commands.rs` dispatch+wrapper!+main.rs，demo handler；`preview/import_sse50_financials_csv` 仅 Tauri direct command+main.rs，commands.rs dispatch 与 web-adapter 显式 unsupported，`research-model` desktop-only 策略；只读槽 `sse50-research-readonly` 与 `sse50-import-form` 分离，T3 后台不重绘/不触表单；contract-sync 无新增 allowlist。验证：新增 Rust 11/Node 2 先失败后通过；`scripts/test.ps1 -Smoke` → `TEST_OK`/`SMOKE_OK`，Rust **550 passed / 0 failed / 1 ignored**、helper 6、Node **199 passed / 0 failed**、clippy `-D warnings` 通过；真实 debug `--serve --data-dir target/sse50-accept/data` 隔离入口：`get_sse50_research` 返回 50 名单/5 模板/默认 600028、换 600036 正确、估值缺失「暂无」+`VALUATION_FACTS_MISSING`，写隔离本地 `sse50/valuation-facts.json` 后估值「值得研究」PE 6.50/source 回显；serve 对 preview/import 显式 unsupported；测试进程已停止。**NOT_RUN**：真实 Tauri/WebView2 新页签视觉/交互/焦点/读屏、桌面 CSV 选择→确认导入落盘真实 GUI 路径、桌面本地估值事实显示截图、东财手工辅助抓取回归、真实发布/安装验证；已安装 `E:\Shisui\Shisui.exe` 1.5.2 未替换、未改 installer/version.4th/发布产物/更新源。验收见 `docs/acceptance/shisui/sse50-minimal-2026-12-17/report.md`；A-01/§8/账本状态等用户验收后再改。

- **2026-12-20 全面审查 P0+P1 修复批（23 项，分 5 个代码提交 + 1 个文档/验收提交，本地提交未 push；版本保持 1.5.2）**：基线 `83493bb`（`origin/main = eff7716`）；代码提交：`6bb87dc`（`fix(security)`：数据目录隔离/Pack 路径/serve/更新/AI/OCR/schtasks 防护）、`f3e8ec2`（`fix(installer)`：helper `system32_exe`/`prune-obsolete`/现代升级允许文件、`version.4th` 与 BOM 校验、`--version-info` 复核、隐藏 PowerShell 静态守卫升级、CI 显式 `-ExePath`）、`bd45c75`（`fix(data)`：SQLite 降级 stale/K 线余量/跨年日历/增量 Pack `conflict_checked`/CSIndex 成分关闭与 PIT 分区/`MIGRATE_LOCK`+原子备份/`report.rs` 离线夹具修正）、`d1d290a`（`fix(research)`：MACD 收盘完整性/PE 无效日排除/季度非重叠 horizon/移除实时总股本回填/schema v3 下 `total_assets` 与代理负债率/分红缺失 `COALESCE` 保留）、`b473d7d`（`fix(ui)`：`bindAiEditor(editor)`/SSE50 选择器外置与焦点归还/`#detail-panel` 清理与 `#etf-verify` 作用域/窄屏样式/web 适配对齐）。文档与验收提交：`docs(acceptance): sync docs and record P0/P1 audit remediation acceptance`（同步 `README.md`、`CHANGELOG.md` `[Unreleased]`、`docs/PLAN.md` §13、`docs/AGENT_MEMORY.md`、`installer/UPDATE_SIGNING.md`、`installer/payload/README.txt` 与新建 `docs/acceptance/shisui/audit-p0-p1-2026-12-20/report.md`）。隔离 `$env:APPDATA` 门禁 `scripts/test.ps1 -Smoke` 通过：`TEST_OK`、`SMOKE_OK`、`CARGO_PROFILE_GUARDS_OK`、`NO_HIDDEN_POWERSHELL_OK`、7 项安装器自检与 `PATH_GUARD_OK`、`clippy -D warnings` 退出 0、Rust **568 passed / 0 failed / 1 ignored**、helper **10 passed / 0 failed**、Node **205 passed / 0 failed**（11 `node --check` + 10 套件）。**NOT_RUN**：真实 Tauri/WebView2 GUI 交互与截图、真实 NSIS `/S` 与 `/UPDATEVIEW` 安装/升级/卸载矩阵、真实公网数据源联调；P2/P3 审查项留待下一步处理；§8 仍 11 项全部 `[ ]`，A-01 与账本状态未改。

- **2026-12-20 全面审查 P2 修复批（17 项，6 个代码提交 + 1 个文档/验收提交，本地提交未 push；版本保持 1.5.2）**：基线 `87dedc6`（`origin/main = eff7716`）；代码提交：`274a2ed`（`fix(security)`：`P2-01`..`P2-07` OCR/SSRF/`!same_user` 断连/`%SystemRoot%` 绝对路径/独占 `.serve.lock`）、`f01eb83`（`fix(installer)`：`P2-08`..`P2-11` 重解析点前置检查/NSIS 离开页校验与 `/SD IDOK`/PID 句柄与 `--version-info` 超时/`<Settings><Enabled>` XML）、`9b2ecf6`（`fix(research)`：`P2-12`..`P2-14` HS300 PIT `cutoff` 与公告 SQL/罗盘与 ETF 过时检查/`ah_premium_pct` 独立 ID/研报禁用词与多期快照守卫/`financial_fetch` `org_type`/SSE50 负值拒绝）、`02cc2a5`（`fix(data)`：`P2-15` 接入东财 K 线备源/breadth 日期校验/`csindex_pe_{code}` 独立缓存键与统一 `index_pe_series_for`/空两融日期入包跳过/`pack::rollback` 单调回退/Pack 财报 `disclosed_at >=` 与版本表同步/日报显式披露正成本口径与零/负摊薄成本差异）、`7432e1a`（`fix(ui)`：`P2-16`..`P2-17` 研判 `#research-status-slot` 与图表销毁守卫/`.sheet-body` 粘性底栏/`#btn-pick` 桌面专用守卫/HS300 与 SSE50 切页复位及同步忙态/`report.rs` 隔离日历与固定日期/`scripts/check_licenses.ps1`/CI 隔离 `$env:APPDATA`/7 个安装器自检 `try/finally` 与真实 `setup.nsi` 归属断言/`check_versions.ps1` `1.5.2-web`/`contract-sync.test.js` 成员 `.invoke`/`install_ops.rs` 单测/SSE50 `vm` 运行时测试）、`d9de6b8`（`fix(test)`：`smoke_release.ps1` 逐层解包 `IOException` 校验 `SocketException`）。隔离 `$env:APPDATA` 完整门禁 `scripts/test.ps1 -Smoke` 通过：`check_versions.ps1` OK、`CARGO_PROFILE_GUARDS_OK`、`NO_HIDDEN_POWERSHELL_OK`、`LICENSE_COMPLETENESS_OK`、7 项安装器自检与 `PATH_GUARD_OK`、`clippy -D warnings` 退出 0、Rust **`shisui` 586 passed / 0 failed / 1 ignored**、**`shisui-setup-helper` 16 passed / 0 failed**（合计 602 passed）、Node **209 passed / 0 failed**（11 `node --check` + 10 套件）、`SMOKE_OK`（`shisui.exe` sha256 `4ffe0e5187a752495a1d6d8da7f2495e1c1176a3df9dce7733c5cadba76db0a9`）、**`TEST_OK`**。验收记录见 `docs/acceptance/shisui/audit-p2-2026-12-20/report.md`。**NOT_RUN**：真实 Tauri/WebView2 GUI 交互与截图、真实 NSIS `/S` 与 `/UPDATEVIEW` 安装/升级/卸载矩阵、真实公网数据源联调、签发与推送发布；剩余 7 项 P3 暂缓；§8 仍 11 项全部 `[ ]`，A-01 与账本状态未改。

- **2026-12-21 `v1.5.3` 正式发布（1.5.x 小版本，不占用 1.6.0）**：基线 `9c4e018`（CI run `50648098674` success 8m25s）→ 发布准备 `de387ea`（`1.5.3` / `1.5.3.0` / `1.5.3-web`，隔离门禁 `scripts/test.ps1 -Smoke` 通过：Rust 586+16=602 passed / 1 ignored，Node 209 passed，`VERSION_INFO_OK 1.5.3`，`SMOKE_OK`/`TEST_OK`）→ 脚本实测修复 `7f81ae5`（`build_release.ps1`/`publish_update.ps1` `--version-info` 引号与完整性标签归一，CI run `50650780601` success 8m36s）。`build_release.ps1` 产出 `dist/Shisui-Setup-1.5.3.exe`（27,576,564 B，SHA-256 `3cbed5ed29f90ed077e962d36733980da5b536e6a29098c14b983f0f27b17c22`，`ARCHIVE_CHECK=OK`，`SOURCE_CLEAN=True`；`Shisui.exe` SHA-256 `9337c114...`；`shisui-setup-helper.exe` SHA-256 `ccff5be7...`），Release 二进制 `smoke_release.ps1` 输出 `VERSION_INFO_OK 1.5.3` / `SMOKE_OK`。正式签名更新源 `%APPDATA%\ashare-quant\updates\latest.json`（SHA-256 `64bffdef...`）已发布并通过 OpenSSL 独立 Ed25519 验签（`Signature Verified Successfully`）；annotated tag `v1.5.3`（`5d5b122a`）与 GitHub Release `https://github.com/xiu-xinba/shisui/releases/tag/v1.5.3`（`Latest`）已发布，回下复算 SHA-256 与字节数完全一致（`RELEASE_DOWNLOAD_VERIFIED_OK`）。验收记录见 [v1.5.3 发布验收](acceptance/shisui/1.5.3-2026-12-21/report.md)；**NOT_RUN**：真实 GUI、用户应用内 1.5.2→1.5.3 `/UPDATEVIEW` 实测、真实 NSIS `/S` 卸载矩阵与公网联调；剩余 7 项 P3 暂缓，§8 仍 11 项全部 `[ ]`，A-01 未改。

- **2026-12-21 全面审查 P3 修复批（7 项，`P3-01`..`P3-07`，本地提交未 push，版本保持 1.5.3）**：在 `c88bc5c` 补录用户 1.5.2→1.5.3 实机升级验收之后，分 3 个主题提交完成全部 7 项 P3：`88134ae`（P3-A：`P3-01`..`P3-03` 更新暂存清理、`--serve` 单头 UTF-8 校验与 `connection_owner_pid` 边界校验、`--data-dir` 跳过宿主机计划任务、`winutil` `read_unaligned`、`publish_update.ps1` `helper_exe_sha256`/遗弃互斥锁、`init_update_signing.ps1` 原子替换）、`537da70`（P3-B：`P3-04`..`P3-06` `BTreeSet` 去重、复用旧 Key 重跑 HTTPS 校验、`mask_email`/OpenCode Key trim、`TaskOpGuard`、`--version-info` 拒绝标志路径、`pe_assess` `DATA_STALE`/`spread_assess` 冲突原因码/`breadth_stale` 摘要顺序、`report.rs` Section 七保留 `origin`/`reason`、`http.rs` 拒 `3xx`、`quotes` `core_date`、K 线与成本 `is_finite()` 及 9 处前端无障碍/图表销毁/焦点归还/堆栈脱敏修复）以及本 P3-C 提交（`P3-07`：`compass.rs` 元数据、`UX-CONTRACT`/`DESIGN`/`README`/`PRODUCT`/`PLAN`/`payload/README.txt` 同步、6 处断链修复与 2 处路径脱敏、`CHANGELOG` `[Unreleased]` 与验收报告）。隔离 `$env:APPDATA` 全量门禁 `scripts/test.ps1 -Smoke` 通过：`VERSION_INFO_OK 1.5.3`、`CARGO_PROFILE_GUARDS_OK`、`NO_HIDDEN_POWERSHELL_OK`、`LICENSE_COMPLETENESS_OK`、7 项安装器自检 + `PATH_GUARD_OK`、`clippy -D warnings` 0 警告、Rust **`shisui` 593 passed / 0 failed / 1 ignored** + **`shisui-setup-helper` 16 passed / 0 failed**（合计 **609 passed**）、Node **210 passed / 0 failed**（11 `node --check` + 10 套件）、`SMOKE_OK`（`shisui.exe` sha256 `42118182f1d1064b3b546303d662d48ac419c3207fb413c9e023324520ab49c9`）、**`TEST_OK`**。验收记录见 [audit-p3-2026-12-21](acceptance/shisui/audit-p3-2026-12-21/report.md)。**NOT_RUN / 未纳入本批**：真实 Tauri/WebView2 GUI 交互截图、真实 NSIS `/S` 卸载矩阵与 VM 回归、腾讯 K 线手/股实盘口径复核、自定义 `--data-dir` 凭据 DPAPI/ACL 加密迁移、`B-17` 重复证券代码产品语义拍板；§8 仍 11 项 `[ ]`，A-01 与 `Cargo.toml`/`Cargo.lock` 未改。

- **2026-12-21 历史分支归档 + `B-17` 重复代码阻断 + 术语表与新手解释（本地提交，版本保持 1.5.3）**：在 P3 批次（`c88bc5c..2cb728b`）推送至 `origin/main` 后，经用户确认按序执行：① 对历史实验分支 `recover/qoder-floating-ui`（`73db989`）创建本地归档 annotated tag `archive/qoder-floating-ui-2026-12-12` 并删除分支（不合并）；② 提交 `ef6fe28` 实现 `B-17`（方案 A）：`holdings-model.js` 新增 `findDuplicateCodes()` 且 `mergeOcr()` 拒绝同批次重复有效证券代码，导入预览标红 `.row-duplicate` / `aria-invalid` / `#import-dup-hint` 并在 `mergePreview()` 阻断落盘直到删重或改码；③ 提交 `6361c74` 实现「术语表与新手解释」（`layout-model.js` `GLOSSARY_ITEMS`/`filterGlossary` 覆盖 PE 分位/ERP/MA200/折溢价/跟踪误差/风险预算六项指标，零交易指令与收益承诺；接入「设置 → 快捷键与帮助」可筛选卡片与研判页脚注直达入口）。隔离 `$env:APPDATA` 全量门禁 `scripts/test.ps1 -Smoke` 通过：Rust **593 + 16 = 609 passed / 0 failed / 1 ignored**、Node **214 passed / 0 failed**（11 `node --check` + 10 套件）、`clippy -D warnings` 0 警告、`SMOKE_OK`（`shisui.exe` sha256 `5e0144a3ffcb9534c890b6158dbaacc952717bea4ca8694ec880ac998cae814f`）、**`TEST_OK`**。验收记录见 [b17-glossary-2026-12-21](acceptance/shisui/b17-glossary-2026-12-21/report.md)；真实 Tauri/WebView2 GUI 截图与读屏焦点为 `NOT_RUN`；§8 仍保持 11 项 `[ ]`（待用户确认是否勾销术语表项）。

- **2026-12-21 台账清账 + 批次 2 收口（`A-16` / `A-06` / `B-38` / `B-04` / `C-10` / `C-13`，已推 `origin/main`，CI `50794396061` `success`）**：① `310333a` 勾销已确认的 `A-01`/`A-04`/`A-07`/`B-17`/`D-01` 并推送 `2cb728b..310333a` 至 `origin/main`；② `8f2ec40` 实现 `A-16`（`MarketSnapshot`/`EvidenceSnapshot` 与日报/研报 Markdown 透传真实使用的 `pack_id` + `manifest_sha256`）；③ `8a954c6` 实现 `A-06`（`compassReviewReminder()` 严格日期校验 + 罗盘决策日志与摘要 chip 本地只读复盘提醒，不含交易建议）；④ `2cf9870` 补齐 `B-38`（写盘失败保留旧文件）、`B-04`（盘前/收盘后目标日缓存重抓与节流窗口）、`C-10`（受控本地 loopback AI 回包/超时/500/绝不泄露 Key）与 `C-13`（真实 `--serve` 中途停机断连/锁释放/重启旧 token 401/新 token 恢复探针）。隔离 `$env:APPDATA` 全量门禁 `scripts/test.ps1 -Smoke` 通过：Rust **`shisui` 598 + helper 16 = 614 passed / 0 failed / 1 ignored**、Node **216 passed / 0 failed**（11 `node --check` + 10 套件）、`clippy -D warnings` 0 警告、`SERVE_STOPPED_REFUSED_OK`/`SERVE_RESTART_OLD_TOKEN_401_OK`/`SERVE_RESTART_RECOVERY_OK`/`SMOKE_OK`（`shisui.exe` sha256 `8c8e5a695768726a23c801d029da5557290f7f1edf8789ffaccbab7f38ba1d71`）、**`TEST_OK`**。账本统计更新为 **92 行 = 已覆盖 45 / 仍开放 38 / 明确不做 9 / 无法确认 0**，§8 同步勾选「决策日志导出/复盘提醒」。验收记录见 [batch2-remediation-2026-12-21](acceptance/shisui/batch2-remediation-2026-12-21/report.md)。

- **2026-12-21 路线 A 主线收口（`A-02` 2.0 研究 Spike + `A-03` 1.4.0 真实样本外诊断报告，版本保持 1.5.3）**：① 定稿 [`docs/rules/research-spike-2.0.md`](rules/research-spike-2.0.md) 并在 `market-review-rules.md` 建立交叉引用，锁定 6 指数数据就绪矩阵、代表性 ETF 确定性排序、未复权/防未来函数月周线口径、`shisui-compass-analysis/2` 预注册阈值与无记忆状态机、3 折非重叠 Walk-Forward 协议与 8 项准入阻断闸门，以及 1.5–2.0 资产域边界；② 隔离实盘运行 `shisui.exe --compass-walkforward` 暴露并修复 2 处真实生产缺陷：`kline.rs` 拉取 CSIndex 全量 `index-perf` 时同步通过 `valid_pe_db_rows` 预热 SQLite `index_valuation` 并将 CSIndex `index-perf` 超时调至 25s（`http_text_with_timeout`），根治 `000016` 紧随其后二次 1.75 MB 请求超时回退至 `danjuan` 周频问题；`real_data.rs` 改为透传实际 `active_source` 并在非 `399006` 降级时显式记录 `PE_SOURCE_FALLBACK:*`/`DIVIDEND_SOURCE_FALLBACK:*`，消除 `399006` 与降级场景来源错标 `"csindex"` 的问题；③ 冻结 6 指数隔离实盘样本外诊断报告 [compass-walkforward-2026-12-21/report.md](acceptance/shisui/compass-walkforward-2026-12-21/report.md)（报告 98,194 B，SHA-256 `d55baf7320b04609de2191950151182890f6b4969f4834e5fbcefd1e3a17f808`；`000300`/`000016`/`000905`/`000688`/`H30269` 均完成 3 折样本外评估、`399006` 蛋卷周频 516 点诚实保持 `InsufficientSample`，全部 6 指数 `conclusion_allowed=false` 完整保留 8 项策略阻断；历史 PIT 另留 `B-07`/1.6.0）。隔离 `$env:APPDATA` 全量门禁 `scripts/test.ps1 -Smoke` 通过：Rust **`shisui` 600 + helper 16 = 616 passed / 0 failed / 1 ignored**、Node **216 passed / 0 failed**（11 `node --check` + 10 套件）、`clippy -D warnings` 0 警告、`SMOKE_OK`（`shisui.exe` sha256 `650ba263f12dca5c41483db2975515059ea40fc9c57b86ea9ae73c6a640ad6ae`）、**`TEST_OK`**。账本统计更新为 **92 行 = 已覆盖 47 / 仍开放 36 / 明确不做 9 / 无法确认 0**，§8 同步勾选「2.0 研究 spike」与「1.4.0 ETF 罗盘」。

- **2026-12-21 1.6.0 数据层本机收口批（`A-13` / `A-14` / `A-17` 关闭 + `A-20` 统一 PIT 契约与审计，已随 `v1.5.4` 发布）**：① `core::reconcile`（`A-13`）落地统一多源容差、`Reject`/`PreferPrimaryWithAlert`（严禁平均）、确定性优先级选主、原因码与 `<data_dir>/reconcile_conflicts.json` 原子去重台账；② `core::pit`（`A-20` 契约/守卫/审计，因 12 个行情/估值/宏观数据集仍缺上游历史 `published_at` 而保持开放）落地 `check_pit_visibility` 守卫与全 18 数据集 `pit_audit_summary_at`；③ `raw_archive::summarize_at` + `pack_cmd::DataHealth` + `research-model.js`/`app.js`（`A-14`）补齐 Raw 原始归档、冲突台账、质量失败聚合、PIT 覆盖与增量 ETL 状态展示；④ `core::etl` + `--sync-incremental`（`A-17`）落地交易日历门控、SQLite 水位跳更/重试、公告永不默认、`reports/etl_incremental_last.json` 落盘及 opt-in 08:45 计划任务纯函数校验（绝不默认创建系统任务），并加入 `smoke_release.ps1` 离线真实进程探针 `ETL_DRY_RUN_CLOSED_OK`/`ETL_DRY_RUN_TRADING_OK`。隔离 `$env:APPDATA` 全量门禁 `scripts/test.ps1 -Smoke` 通过：Rust **`shisui` 612 + helper 16 = 628 passed / 0 failed / 1 ignored**、Node **217 passed / 0 failed**（11 `node --check` + 10 套件）、`clippy -D warnings` 0 警告、`SMOKE_OK`（`shisui.exe` sha256 `5a87881110b76ff80f0d332a2b68895313d9cf3b836cf12aff63c144e592c4d4`）、**`TEST_OK`**。账本统计更新为 **92 行 = 已覆盖 50 / 仍开放 33 / 明确不做 9 / 无法确认 0**；§8 `1.6.0` 因历史 PIT 成分官方源、SZSE 份额与全市场广度未就绪保持 `[ ]`。验收记录见 [data-layer-160-2026-12-21](acceptance/shisui/data-layer-160-2026-12-21/report.md)。

- **2026-12-21 `v1.5.4` 正式发布（1.5.x 小版本，不占用 1.6.0）**：修复 C-10 loopback mock Windows TCP RST 竞态（`8cae566`，CI `50808766662` `success`）→ 版本准备 `938d2aa`（`1.5.4` / `1.5.4.0` / `1.5.4-web`，隔离门禁 Rust 612+16=628 passed / Node 217 passed / `VERSION_INFO_OK 1.5.4` / `SMOKE_OK` / `TEST_OK`，CI `50814874686` `success`）→ Release GUI 子系统冒烟适配 `28cce28`（CI `50846506751` `success` 7m55s）。`build_release.ps1` 在洁净提交 `28cce28` 产出 `dist/Shisui-Setup-1.5.4.exe`（27,657,243 B，SHA-256 `331701687b93dd3785dcc0a8c819a957afab6d8e64e3bb9370cfe63c2d830bc0`，`ARCHIVE_CHECK=OK`，`SOURCE_CLEAN=True`；`Shisui.exe` SHA-256 `24a0993e...`；`shisui-setup-helper.exe` SHA-256 `6a8fd934...`），Release 二进制隔离 `smoke_release.ps1` 输出 `VERSION_INFO_OK 1.5.4` / `ETL_DRY_RUN_CLOSED_OK` / `ETL_DRY_RUN_TRADING_OK` / `SMOKE_OK`。正式签名更新源 `%APPDATA%\ashare-quant\updates\latest.json`（SHA-256 `58f0f7c4...`）已发布并通过 OpenSSL 独立 Ed25519 验签（`Signature Verified Successfully`）；annotated tag `v1.5.4`（`b1832d40`）与 GitHub Release `https://github.com/xiu-xinba/shisui/releases/tag/v1.5.4`（`Latest`）已发布，回下复算 SHA-256 与字节数完全一致（`RELEASE_DOWNLOAD_VERIFIED_OK`）。验收记录见 [v1.5.4 发布验收](acceptance/shisui/1.5.4-2026-12-21/report.md)；**NOT_RUN**：用户本机应用内 `1.5.3 → 1.5.4` `/UPDATEVIEW` 升级实测、真实 GUI 视觉复核与隔离 VM `/S` 卸载矩阵。
- **2026-12-22 1.7.0 海外观察域前置 Spike + 最小只读 + NYSE Rule 7.2 交易日历落地（不升版本、未发版）**：完成 U.S. Treasury（par/real yield）、CFETS USD/CNY、`100.SPX`/`100.NDX100` 与 `513500`/`513100`/`159941` QDII 实网 Spike 与规格 [overseas-domain-1.7.0.md](rules/overseas-domain-1.7.0.md)；交付 Rust `core::us_calendar`（NYSE Rule 7.2 常规 10 假日、EST/EDT 夏令时、目标交易日与跳休市滞后统计）、`core::overseas`（含美债/美股指数滞后 `stale` 守卫）、`source_registry`/`pit` 登记、`get_overseas_research`（`spawn_blocking`）、`research-model.js::overseasResearchView`、`web-adapter.js::demoOverseasResearch` 及研判页「海外观察」只读子页签。隔离 `$env:APPDATA` 门禁通过（`clippy -D warnings` 0 警告；Rust 622+16=638 passed / 1 ignored；Node 219 passed；`SMOKE_OK` / `TEST_OK`），并通过隔离 `--serve` 实网探针确认 `US_CAL`（`2026-12-21 16:45 EST`, `after_close`, `target=2026-12-21`）与美债/CFETS/SPX/NDX100/3 只 QDII 全真实装配。验收记录见 [overseas-170-2026-12-22](acceptance/shisui/overseas-170-2026-12-22/report.md)；**NOT_RUN**：官方许可海外指数估值与真实 WebView2 GUI 视觉复核。
- **2026-12-22 `v1.5.5` 正式发布（1.5.x 小版本，不占用 `1.7.0`）**：版本准备提交 `69e4dce`（`1.5.5` / `1.5.5.0` / `1.5.5-web`，隔离门禁 Rust 622+16=638 passed / Node 219 passed / `VERSION_INFO_OK 1.5.5` / `SMOKE_OK` / `TEST_OK`，GitHub Actions CI run `50907910019` `success` 7m54s）。`build_release.ps1` 在洁净提交 `69e4dce` 产出 `dist/Shisui-Setup-1.5.5.exe`（27,703,772 B，SHA-256 `86677f2c175ace110d78f9d2bc4337d8ab2761a7b1e331da02cc5ab12036d6ac`，`SOURCE_CLEAN=True`，`ARCHIVE_CHECK=OK`；`Shisui.exe` SHA-256 `c6ffc103...`；`shisui-setup-helper.exe` SHA-256 `12a9d1ee...`），Release 二进制隔离 `smoke_release.ps1` 输出 `VERSION_INFO_OK 1.5.5` / `ETL_DRY_RUN_CLOSED_OK` / `ETL_DRY_RUN_TRADING_OK` / `SMOKE_OK`。正式签名更新源 `%APPDATA%\ashare-quant\updates\latest.json`（SHA-256 `80a45ed1...`）已发布并通过 OpenSSL 独立 Ed25519 验签（`Signature Verified Successfully`）；annotated tag `v1.5.5`（`a04e3cd6`）与 GitHub Release `https://github.com/xiu-xinba/shisui/releases/tag/v1.5.5`（`Latest`）已发布，回下复算字节数与 SHA-256 完全一致（`RELEASE_DOWNLOAD_VERIFIED_OK`）。验收记录见 [v1.5.5 发布验收](acceptance/shisui/1.5.5-2026-12-22/report.md)；**NOT_RUN**：用户本机应用内 `1.5.4 → 1.5.5` `/UPDATEVIEW` 升级实测、真实 GUI 视觉复核与隔离 VM `/S` 卸载矩阵。
- **2026-12-23 `v1.5.6` 正式发布（1.5.x 小版本：每日研判软件内直接查看 + 按需导出文件）**：实现提交 `144e72a` + 版本准备提交 `9698f0d`（`1.5.6` / `1.5.6.0` / `1.5.6-web`，隔离门禁 Rust 623+16=639 passed / Node 221 passed / `VERSION_INFO_OK 1.5.6` / `SMOKE_OK` / `TEST_OK`，GitHub Actions CI run `51342647050` `success` 10m7s）。`build_release.ps1` 在洁净提交 `9698f0d` 产出 `dist/Shisui-Setup-1.5.6.exe`（27,726,815 B，SHA-256 `62dc373c8c4b08253f400c052bc1867bab0e7f04e2769b636e07f4e76e76bf72`，`SOURCE_CLEAN=True`，`ARCHIVE_CHECK=OK`；`Shisui.exe` SHA-256 `5f0409bd...`；`shisui-setup-helper.exe` SHA-256 `e32d13ae...`），Release 二进制隔离 `smoke_release.ps1` 输出 `VERSION_INFO_OK 1.5.6` / `ETL_DRY_RUN_CLOSED_OK` / `ETL_DRY_RUN_TRADING_OK` / `SMOKE_OK`。正式签名更新源 `%APPDATA%\ashare-quant\updates\latest.json`（SHA-256 `68f1d913...`）已发布并通过 OpenSSL 独立 Ed25519 验签（`Signature Verified Successfully`）；annotated tag `v1.5.6`（`75ddca16`）与 GitHub Release `https://github.com/xiu-xinba/shisui/releases/tag/v1.5.6`（`Latest`）已发布，回下复算字节数与 SHA-256 完全一致（`RELEASE_DOWNLOAD_VERIFIED_OK`）。验收记录见 [v1.5.6 发布验收](acceptance/shisui/1.5.6-2026-12-23/report.md)；**NOT_RUN**：用户本机应用内 `1.5.5 → 1.5.6` `/UPDATEVIEW` 升级实测、真实 GUI 另存为与视觉复核及隔离 VM `/S` 卸载矩阵。
- **2026-12-23 `1.5.6.1` 四段小步发布（软件内每日研判排版升级，四段无 tag）**：排版升级 `07334e4` + 版本准备 `2585e84`（`Cargo 1.5.6` / `version.4th = 1` / PE `1.5.6.1`，隔离门禁 Rust 623+16=639 passed / Node 221 passed / `VERSION_INFO_OK 1.5.6.1` / `SMOKE_OK` / `TEST_OK`，GitHub Actions CI run `51353113041` `success` 5m50s）。`build_release.ps1` 在洁净提交 `2585e84` 产出 `dist/Shisui-Setup-1.5.6.1.exe`（27,727,450 B，SHA-256 `de0ac166ff711de1fa0e1324b083f85369a4bd6a1a5a18db57ad6878b675f8b3`，`SOURCE_CLEAN=True`，`ARCHIVE_CHECK=OK`），Release 二进制隔离 `smoke_release.ps1` 输出 `VERSION_INFO_OK 1.5.6.1` / `SMOKE_OK`。正式签名更新源 `%APPDATA%\ashare-quant\updates\latest.json`（SHA-256 `fc525b43...`）已发布并通过 OpenSSL 独立 Ed25519 验签（`Signature Verified Successfully`）。验收记录见 [1.5.6.1 发布验收](acceptance/shisui/1.5.6.1-2026-12-23/report.md)；**NOT_RUN**：本机应用内 `1.5.6 → 1.5.6.1` `/UPDATEVIEW` 升级与排版视觉实机复核及隔离 VM `/S` 卸载矩阵。
- **2026-12-23 `v1.5.7` 正式发布（1.5.x 小版本：设置页分类重构 + 整合 1.5.6.1 每日研判排版）**：设置页重构 `c17390a` + 版本准备 `fc20f9a`（`1.5.7` / `1.5.7.0` / `1.5.7-web`，隔离门禁 Rust 623+16=639 passed / Node 222 passed / `VERSION_INFO_OK 1.5.7` / `SMOKE_OK` / `TEST_OK`，GitHub Actions CI run `51358693798` `success` 6m44s）。`build_release.ps1` 在洁净提交 `fc20f9a` 产出 `dist/Shisui-Setup-1.5.7.exe`（27,722,957 B，SHA-256 `e22f961553e4bde3b49992536796bb3ffc00a676afc7c3f0142b62cd0d8eeab9`，`SOURCE_CLEAN=True`，`ARCHIVE_CHECK=OK`；`Shisui.exe` SHA-256 `556bc14c...`；`shisui-setup-helper.exe` SHA-256 `69bc752e...`），Release 二进制隔离 `smoke_release.ps1` 输出 `VERSION_INFO_OK 1.5.7` / `ETL_DRY_RUN_CLOSED_OK` / `ETL_DRY_RUN_TRADING_OK` / `SMOKE_OK`。正式签名更新源 `%APPDATA%\ashare-quant\updates\latest.json`（SHA-256 `a20cf08a...`）已发布并通过 OpenSSL 独立 Ed25519 验签（`Signature Verified Successfully`）；annotated tag `v1.5.7`（`5e184df1`）与 GitHub Release `https://github.com/xiu-xinba/shisui/releases/tag/v1.5.7`（`Latest`）已发布，回下复算字节数与 SHA-256 完全一致（`RELEASE_DOWNLOAD_VERIFIED_OK`）。验收记录见 [v1.5.7 发布验收](acceptance/shisui/1.5.7-2026-12-23/report.md)；**NOT_RUN**：用户本机应用内 `1.5.6.1 → 1.5.7` `/UPDATEVIEW` 升级与设置侧栏深浅色视觉实机复核及隔离 VM `/S` 卸载矩阵。
- **2026-12-23 `1.5.7.1` 四段小步发布（设置页全屏展示 + 导航去图标，四段无 tag）**：样式调整 `3e25435` + 版本准备 `c243eb6`（`Cargo 1.5.7` / `version.4th = 1` / PE `1.5.7.1`，隔离门禁 Rust 623+16=639 passed / Node 222 passed / `VERSION_INFO_OK 1.5.7.1` / `SMOKE_OK` / `TEST_OK`，GitHub Actions CI run `51365264802` `success` 10m17s）。`build_release.ps1` 在洁净提交 `c243eb6` 产出 `dist/Shisui-Setup-1.5.7.1.exe`（27,724,177 B，SHA-256 `56143375cdfa2791b39cc2576a18e20e191d0e6425824e60ddceaf3c6c6e5b80`，`SOURCE_CLEAN=True`，`ARCHIVE_CHECK=OK`），Release 二进制隔离 `smoke_release.ps1` 输出 `VERSION_INFO_OK 1.5.7.1` / `SMOKE_OK`。正式签名更新源 `%APPDATA%\ashare-quant\updates\latest.json`（SHA-256 `fd9c6dbd...`）已发布并通过 OpenSSL 独立 Ed25519 验签（`Signature Verified Successfully`）。验收记录见 [1.5.7.1 发布验收](acceptance/shisui/1.5.7.1-2026-12-23/report.md)；**NOT_RUN**：本机应用内 `1.5.7 → 1.5.7.1` `/UPDATEVIEW` 升级与全屏设置页视觉实机复核及隔离 VM `/S` 卸载矩阵。用户约定：后续同类小更新统一只递增第 4 位（`installer/version.4th`），不升 3 段版本号。


- **2026-12-24 本机网页版入口 `--serve-web`（未改版本、未发布、未改快捷方式；代码提交 `c4923c1`）**：新增真正可由桌面快捷方式启动的本机网页版模式：固定真实 `%APPDATA%\ashare-quant`（拒绝 `--data-dir`/`--web-dir`），Tauri `generate_context!()` 内嵌前端资源（不依赖安装目录 `src/`），保留路径清理/扩展名白名单/CSP/token 注入，默认随机端口仅绑 `127.0.0.1` 并通过 `explorer.exe` 打开默认浏览器（token 不入 URL、无控制台）；桌面壳在单实例插件 `build()` 后、创建 WebView2 前获取与网页版共用的 `.serve.lock`，网页占锁→桌面原生提示 exit 2，桌面占锁→网页原生提示 exit 1；仅网页模式注入 `src/serve-presence.js`，页面通过带 token 的 `GET /api/serve-presence` SSE 流登记活跃标签（服务端 500ms 心跳，不使用 `setInterval`），最后标签断开后 2.5s 宽限自动关闭 listener、释放锁并 exit 0，多标签/刷新重连/RST 无 `pagehide` 断开均有界退出。门禁 `scripts/test.ps1 -Smoke` PASS（`FINAL_GATE_EXIT=0`、`TEST_OK`/`SMOKE_OK`、`VERSION_INFO_OK 1.5.7.1`、Rust `629 + 16 = 645 passed / 0 failed / 1 ignored`、Node 11 套件 228 passed、clippy 0 警告、`NO_HIDDEN_POWERSHELL_OK`）；release 模式本地构建 exe（25,801,728 B，SHA-256 `61f65abce0e621c8c09b8213268339218f310797e0ad7255063500759f69dda5`）隔离进程测试全通过：最后标签关闭 exit 0 2,528ms、RST 断开 exit 0 2,558ms、锁冲突网页 exit 1/桌面 exit 2、锁释放可重启。`README` 网页模式章节、`CHANGELOG [Unreleased]`、验收记录 [serve-web-entry-2026-12-24](acceptance/shisui/serve-web-entry-2026-12-24/report.md) 同步；**NOT_RUN**：真实默认浏览器/页面 JS/原生 MessageBox 视觉、正常桌面 GUI 全流程、安装器/发布链；旧 `E:\Shisui` 1.5.7.1 与旧快捷方式未动，且旧桌面版不含共享锁；建议发布版本待用户确认（小更新按最新约定 1.5.7.2 四段，或新功能 1.5.8 三段）。


- **2026-12-24 `v1.5.7.2` 四段小步发布、安装与桌面网页版快捷方式启用（四段无 tag / 无 GitHub Release）**：版本准备 `99e5e08`（Cargo/tauri `1.5.7`、`version.4th=2`、PE `1.5.7.2`）已推送 `origin/main`；隔离门禁 `scripts/test.ps1 -Smoke` PASS（`VERSION_INFO_OK 1.5.7.2`、Rust `629+16=645 passed / 1 ignored`、Node 11 套件 `228 passed`、`SERVE_WEB_PROCESS_TEST_OK`、`SMOKE_OK`/`TEST_OK`）；GitHub Actions CI run `51549678496` **success**。`installer/build_release.ps1` 在洁净提交 `99e5e08` 产出 `dist/Shisui-Setup-1.5.7.2.exe`（27,838,669 B，SHA-256 `a4759bf576a12e1e8938faed439d3f11d097bedb3fa7062fb86e8409e31e3edc`，`SOURCE_CLEAN=True`、`ARCHIVE_CHECK=OK`、`INSTALL_FILES=652`），payload exe SHA-256 `9a3188938f3b8a27ae8bd0734ea32815d82730dc7a8d690f3194d167c255f171`、helper `cb59d492d8952fa508ccbbd8774b7e38f68f2f487d9834bad8ab7ec9cf0ddd8d`；release 冒烟与 serve-web 进程测试全 PASS（最后连接关闭 2526ms exit 0、RST 断开 2553ms exit 0）。本地签名更新源 `publish_update.ps1` 发布至 `%APPDATA%\ashare-quant\updates`：`latest.json` version `1.5.7.2`、package 哈希与安装包一致、独立 OpenSSL Ed25519 验签 `Signature Verified Successfully`。执行 `Shisui-Setup-1.5.7.2.exe /S /D=E:\Shisui` 原生升级安装 exit 0：安装后 `E:\Shisui\Shisui.exe` SHA-256 与 payload 一致、注册表 `DisplayVersion=1.5.7.2`、`--version-info` 输出 `1.5.7.2`；真实 `shisui.db` 安装前后 SHA-256/大小/修改时间完全一致（未触碰真实数据）；针对已安装 exe 的隔离 serve-web 进程测试全 PASS。桌面新建 `拾穗 · 网页版.lnk`（Target=`E:\Shisui\Shisui.exe`、Args=`--serve-web`、图标=exe,0）并删除旧 `拾穗 · 网页预览.lnk`（旧 file:// demo），保留 `拾穗.lnk`。验收见 [1.5.7.2 发布安装验收](acceptance/shisui/1.5.7.2-2026-12-24/report.md)；**NOT_RUN**：真实双击后的默认浏览器页面视觉/真实页面 JS 首连点检、应用内 `/UPDATEVIEW` 从 1.5.7.1→1.5.7.2 升级、卸载/回滚、原生 MessageBox 视觉、隔离 VM/第二用户矩阵；已知边界：页面未成功加载前浏览器被强杀/脚本永远不执行时未实现首次连接超时。


- **2026-12-25 修复真实浏览器网页版不退出并发布 `v1.5.7.3`（四段无 tag / 无 GitHub Release）**：用户反馈双击「拾穗 · 网页版」报「桌面版拾穗正在运行」但未开软件；诊断发现 2026-12-24 17:10:16 启动的 `E:\Shisui\Shisui.exe --serve-web`（PID 18548）仍监听 58001 并持有 `.serve.lock`。根因：`src/bridge.js` 在底部加载时读取并删除 `shisui-serve-token` meta，而 1.5.7.2 注入的 `serve-presence.js` 带 `defer`，晚于 bridge.js 执行时才读 token，于是提前 return，presence 从未连接、服务永不退出。修复 `1769a93`：presence 脚本改为 head 内同步脚本（去 `defer`），早于 bridge.js 捕获 token；Rust 资源测试新增无 defer/顺序断言；新增 `scripts/test_serve_web_edge.js`，隔离 APPDATA 下真实 headless Edge + CDP 验证页面加载、token meta 被 bridge 消费、页面打开服务存活、关闭浏览器后 5s 内 exit 0。版本准备 `1463077`（Cargo/tauri 1.5.7、version.4th=3、PE 1.5.7.3）已推送 main；门禁 `scripts/test.ps1 -Smoke` PASS（`VERSION_INFO_OK 1.5.7.3`、Rust 629+16=645 passed / 1 ignored、Node 11 套件 228 passed、`SERVE_WEB_PROCESS_TEST_OK`、`SMOKE_OK`/`TEST_OK`）；GitHub Actions CI run `51744335503` success。`build_release.ps1` 在洁净提交 `1463077` 产出 `dist/Shisui-Setup-1.5.7.3.exe`（27,840,295 B，SHA-256 `e52f876fcab375cd3ebe2f126f06d9a0fe180ace1ed7211e3d0e921cebf19dc6`，`SOURCE_CLEAN=True`、`ARCHIVE_CHECK=OK`、`INSTALL_FILES=652`）；payload exe SHA-256 `ff7fc3ef6891f18bb3a91980dff4e101b07bf40b6df83da007ecc2d061498e6b`、helper `6e10049a30b4e7aed8e52a2c2f0573fb5cefa3dc63df75fb882a504491cbabff`。release exe 三路验证 PASS：smoke `SMOKE_OK`、进程测试 2520/2517ms exit 0、真实 Edge 2535ms exit 0。本地签名更新源已发布 1.5.7.3，独立 OpenSSL Ed25519 验签 `Signature Verified Successfully`；NSIS `/S /D=E:\Shisui` 安装 exit 0，安装后 exe 哈希/版本一致、注册表 `DisplayVersion=1.5.7.3`、`--version-info=1.5.7.3`、真实 `shisui.db` 安装前后 SHA-256 `e08fb79e...f956` 未变；已安装 exe 真实 Edge 2582ms exit 0、进程测试 2548/2553ms 通过；快捷方式保持 `E:\Shisui\Shisui.exe --serve-web`。已清理遗留 PID 18548 并确认锁空闲。验收见 [1.5.7.3 修复发布验收](acceptance/shisui/1.5.7.3-2026-12-25/report.md)；**NOT_RUN**：真实双击后的默认浏览器人工视觉点检、应用内 `/UPDATEVIEW` 升级、NSIS 卸载/回滚/VM 矩阵、正常桌面 GUI 与原生 MessageBox 视觉。


- **2026-12-25 `v1.5.7.4` 四段小步发布、侧栏日期修复与安装（四段无 tag / 无 GitHub Release）**：保留并独立提交既有 UI 修复 `050d299`（`src/index.html`/`src/layout.css`/`src/app.js`，展开 `2026年12月24日 周四` 一行、年/月/日/周 `--sans 12px/500/--label-2`、折叠态 10px 两行去除 19px 大号日号；`setSideDate` 输出年/月/日后缀，无效日期回退行情日期/未获取；`node --check` 与 228 项 Node 测试通过）。发布准备 `1212e380b4f72f1e235bca42860f14593452595f`（Cargo/tauri 1.5.7、version.4th=4、PE 1.5.7.4，CHANGELOG 新增 1.5.7.4，README 无必要修改保持不动）已推送 main；CI run `51753773213` **success**。门禁 `scripts/test.ps1 -Smoke` PASS（`VERSION_INFO_OK 1.5.7.4`、Rust 629+16=645 passed / 1 ignored、Node 11 套件 228 passed、`SERVE_WEB_PROCESS_TEST_OK`、`SMOKE_OK`/`TEST_OK`）。`build_release.ps1` 在洁净提交 `1212e38` 产出 `dist/Shisui-Setup-1.5.7.4.exe`（27,836,727 B，SHA-256 `3948e2c3aede461e659d04b8185846b0adf573c9ad323842a8365ed88f55ecb4`，`SOURCE_CLEAN=True`、`ARCHIVE_CHECK=OK`、`INSTALL_FILES=652`）；payload exe SHA-256 `86b9c8521bc47db294154c922f340ad5693ad77b968ebf19a1f8cdba6822821f`、helper `db2786877759844cd7f7fc52d2319911ea99c5843a8509bd93bdfbcc2032af20`。release 验证 PASS：smoke `VERSION_INFO_OK 1.5.7.4`/`SMOKE_OK`；进程测试 2526/2560ms、真实 Edge 2540ms exit 0；dist exe 隔离 `serve-web` 内嵌 HTML/CSS 断言 `rail-date-text` 等结构、12px/500/--sans/--label-2 与折叠 10px 无旧大号类。签名更新源 `publish_update.ps1` 已切换 1.5.7.4（latest.json SHA-256 `f6a7b3a6b660398f839810192af104d63dbf20279b9efc5b2c995dca8c0f285e`，独立 OpenSSL Ed25519 验签 `Signature Verified Successfully`）。安装前无运行中 Shisui 进程，NSIS `/S /D=E:\Shisui` exit 0；安装后 exe/helper 哈希与构建一致、注册表 `DisplayVersion=1.5.7.4`、`--version-info=1.5.7.4`、锁空闲、无残留进程；真实 `shisui.db` 大小/mtime/SHA-256 安装前后一致（`10c44297cd71948d38c0e4b36eaff2d93a1d1801ce5a490e1d73a960dedd8f65`）；已安装 exe 真实 Edge 回归 2555ms exit 0；快捷方式保持「拾穗 · 网页版」→ `E:\Shisui\Shisui.exe --serve-web`。验收见 [1.5.7.4 发布安装验收](acceptance/shisui/1.5.7.4-2026-12-25/report.md)；**NOT_RUN**：真实默认浏览器展开/折叠人工视觉点检、应用内 `/UPDATEVIEW` 升级、NSIS 卸载/回滚/VM 矩阵、正常桌面 GUI 与原生 MessageBox 视觉。

- **2026-12-25 `v1.5.7.5` 四段小步修复、全局字体重设、发布与安装（四段无 tag / 无 GitHub Release）**：独立提交审查修复与四角色字体体系重设 `a100eab`（桌面单写者锁前置到 `tauri_plugin_single_instance` 后独立插件、网页版 `serve-presence.js` Web Locks 多标签 1 连接协调与 token 字符串快照、`test_serve_web.ps1` `.setup()` 隔离探针与临时目录自动清理、`DESIGN.md` 与验收报告路径脱敏同步、`--serif`/`--sans`/`--num`/`--mono` 四角色字体与 ECharts 令牌重设）。发布准备 `4663311d4966946134875bd560628d96c847c4fe`（Cargo/tauri 1.5.7、version.4th=5、PE 1.5.7.5，CHANGELOG 新增 1.5.7.5）已推送 `origin/main`；CI run `51762288794` **success**（8m6s）。隔离门禁 `scripts/test.ps1 -Smoke` PASS（`VERSION_INFO_OK 1.5.7.5`、Rust `630+16` 0 failed / 1 ignored、Node 11 套件含 `serve-presence.test.js` 8/8、`PRE_SETUP_ISOLATED=OK`、`SMOKE_OK`/`TEST_OK`）。`build_release.ps1` 在洁净提交 `4663311` 产出 `dist/Shisui-Setup-1.5.7.5.exe`（27,798,299 B，SHA-256 `28c3b991d55263fa012f1413f42c9fd59d95dfb9bf10939cc9fd3c24945f0091`，`SOURCE_CLEAN=True`、`ARCHIVE_CHECK=OK`、`INSTALL_FILES=652`）；payload exe SHA-256 `c6aa3fa12ac4df233b9926e4ac1edba699ceff1cd95d85ad7d21b533f94b9101`、helper `9622bafc459cf95c1dc08fe0d5067e9b2b7a75ae8bbaef8ae5fb34e26fbbd3f6`。release 三路回归 PASS（smoke `VERSION_INFO_OK 1.5.7.5`/`SMOKE_OK`、进程测试 2523/2549ms、`PRE_SETUP_ISOLATED=OK`、真实 Edge 2540ms exit 0）。本地签名更新源已切换 1.5.7.5（latest.json SHA-256 `7e7d31736219666a7c9aa40e41d24bda76b5931403aea195a3e251bd3260bf37`，独立 OpenSSL Ed25519 验签 `Signature Verified Successfully`）。安装前 `SHISUI_PROCESSES=0`，NSIS `/S /D=E:\Shisui` exit 0；安装后 exe/helper 哈希与构建一致、注册表 `DisplayVersion=1.5.7.5`、`--version-info=1.5.7.5`、锁空闲、无残留进程；真实 `shisui.db` 大小/mtime/SHA-256 安装前后一致（`c1a87c184ba26f1ec36c230b2ab3fb73c99779f5e190d63285a09fc54309cb12`）；已安装 exe 真实 Edge 回归 2580ms exit 0。验收见 [1.5.7.5 发布安装验收](acceptance/shisui/1.5.7.5-2026-12-25/report.md)；**NOT_RUN**：正常桌面 GUI 全流程、应用内 `/UPDATEVIEW` 升级、NSIS 卸载/回滚/VM 矩阵与原生 MessageBox 视觉。