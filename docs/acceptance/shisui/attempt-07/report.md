# 拾穗 / Shisui 独立复验整改报告 · attempt-07（v1.2.22）

- **审查基线**：6d989373972754b440c14f9b4b6b75dc4c25a613（v1.2.19）
- **上一轮安装包构建提交**：4de80cbc1817ae65aa9d218cd80100a61846850c
- **本轮开始提交**：6d98937；开始工作区 clean；旧 attempt-06 报告/证据保留
- **本轮版本链**：1.2.19 → **1.2.20**（安装/发布链）→ **1.2.21**（数据/估值/ETF/日报）→ **1.2.22**（导入/OCR/状态/首屏）
- **最终代码/构建提交**：5d8eb8b759e895a487e6b4762d5013f9a59ed0bb
- **最终验收提交**：本报告所在提交（git log -1 -- docs/acceptance/shisui/attempt-07/report.md）
- **实施者自评**：**IMPLEMENTED_WITH_VALIDATION_GAPS**
  - 代码、构建、归档、发布链、隔离 UI/OCR/DPI 复验完成；真实安装/升级/卸载与真实计划任务写入仍为 NOT_RUN（无 Windows Sandbox/隔离 VM）。
- **边界**：未推送、未发布、未创建远程标签、未写正式更新目录、未读生产私钥；发布验证只用本机测试密钥（与内置公钥匹配）和隔离 updates 目录；GUI 使用合成持仓与独立 APPDATA/LOCALAPPDATA/WebView2 目录；AI 未发真实请求。

---

## 一、提交与版本

| 提交 | 版本 | 内容 |
| --- | --- | --- |
| de3ef2e | 1.2.20 | C2.1/C2.2/C2.3/C2.4、C3.1/C3.2：冲突预检、清单助手、旧卸载器退役、任务查询分类、整组事务、发布互斥、相对路径、文档 |
| 0c3c729 | 1.2.21 | A5、B3.1、B3.2：供应商坏值保留、严格日期、净值缓存校验、分红窗口、有限值、日报同源覆盖 |
| 89cd89d | 1.2.22 | A2/A3/B1/UX：弹层归属、OCR 人工核对、相邻日期、成本状态、总览未就绪、晚到响应、首屏五行 |
| ba2546e | 1.2.22 | 测试脚本 BOM 保持（纯工程） |
| 1b4bb0e | 1.2.22 | 窄窗隐藏详情侧栏但不顶替导入工作面 |
| 0f8722c | 1.2.22 | OCR 未核对提示先于无效行探测；空名称不覆盖已有名称 |
| 5d8eb8b | 1.2.22 | ETF 折溢价/跟踪 null/非有限值显示缺失，不强制转 0.00%（最终构建） |

> src/app.js 是单文件；A2/A3/UX 的前端改动与 B1 一起进入 89cd89d/1b4bb0e/0f8722c/5d8eb8b。纯文档/证据单独提交，不与行为修复混写。

---

## 二、逐项整改

### C2.1（P0）新装不能清理用户已有文件

- **原反例**：目标目录只有 使用说明.txt / task_setup.log 时，冲突预检不拦，SecMain 的 Delete 会删掉用户同名文件；清单路径校验只查首字符/前两位，重解析点未检查。
- **修复位置**：installer/setup.nsi（CheckInstallDirConflict、SecMain）；installer/uninstall_manifest.ps1；installer/uninstall_manifest_selftest.ps1。
- **实际做法**：
  - 冲突预检新增 使用说明.txt、task_setup.log；与 Shisui.exe/README/THIRD_PARTY_NOTICES/daily_report/Uninstall/assets/licenses 一并拦截；静默安装 SetErrorLevel 2 且 Abort，删除动作在其后，预检拒绝时不会发生部分清理。
  - 旧品牌目录清理仍只在 LegacyDir 已由 CangMou.exe/注册项确认时执行；当前目录清理只在冲突预检通过后执行。
  - 清单卸载改由 PowerShell 助手：完整规范化路径、逐组件检查、拒绝绝对/..//通配符/冒号/重解析点；逐文件删除，目录按深度倒序仅删空目录；失败时 NSIS Abort，不继续删除。
- **生产入口/结果**：
  - powershell installer/uninstall_manifest_selftest.ps1 → C2_MANIFEST_SELFTEST_OK；合成目录中自有文件删除、用户/外来文件与 assets/licenses 外来文件保留；..\\outside.txt 被拒绝且外部文件未删。
  - setup.nsi 静态断言无 RMDir /r "$INSTDIR"，含冲突名/助手/归属检查。
- **证据级别**：STATIC + 无副作用模拟；交互/静默安装与真实卸载 **NOT_RUN**（见第四节）。

### C2.2（P0）跨目录升级安全退役旧卸载入口

- **原反例**：1.2.16 安装到旧目录，用户改选新目录后，新安装完成但旧目录 Uninstall.exe 仍可启动；旧版卸载器会递归删除旧目录并可能影响共享入口。
- **修复位置**：installer/setup.nsi（PreviousShisuiDir、SecMain 末尾退役块）。
- **实际做法**：
  - .onInit 记录前代 Shisui 安装目录（旧目录存在 Shisui.exe）。
  - 新安装主程序已落地且 PreviousShisuiDir != $INSTDIR 时，执行 Rename Uninstall.exe → Uninstall.exe.retired-1.2.22；失败用 IfErrors 明确报告并保留旧安装/用户文件，不假装成功。
  - 旧目录只退役卸载入口，不递归删除；用户自建文件与旧 Shisui.exe 保留；注册项/快捷方式/任务由新安装覆盖或迁移。
- **生产入口/结果**：
  - installer/retire_old_selftest.ps1：合成旧目录含 Shisui.exe、Uninstall.exe、用户自建.txt；模拟后旧 Uninstall.exe 不存在、.retired 存在、旧程序与用户文件保留、新 EXE 存在；退役失败用例保留旧入口。输出 C2_RETIRE_SELFTEST_OK。
  - 来源包 SHA256（attempt-05 1.2.16 本地包）：949c0735e1e7b575a06cb1dffc66fe142ad2b7003e964993a2199362e0cc6b68。
  - setup.nsi 静态含 PreviousShisuiDir / Uninstall.exe.retired- / IfErrors retire_failed retire_ok。
- **证据级别**：STATIC + 无副作用模拟；真实 1.2.16→1.2.22 安装矩阵 **NOT_RUN**（无隔离 Windows）。

### C2.3（P1）计划任务真实查询入口正确分类

- **原反例**：任务不存在时 schtasks 先向 stderr 写错误，旧 -QueryOnly 在 ErrorActionPreference=Stop 下先抛异常，返回 4（查询失败），随后 NSIS 跳过用户选中的新建任务。
- **修复位置**：installer/task_migrate.ps1（Invoke-SchtasksQuery、Get-QueryClassification、-SchtasksPath）；setup.nsi（TaskExists 0/1/2 分支）；installer/task_migrate_selftest.ps1。
- **实际做法**：
  - 原生命令在 Continue 作用域执行，先保留 exit code 与 stderr 文本，再分类；不存在→0、存在（含禁用）→3、权限/未知→4。
  - 查询失败 TaskExists=2：保留任务，不创建/不覆盖；迁移只改 Shisui.exe/CangMou.exe 的 Command/Arguments，保留触发器/时间/Enabled。
- **生产入口/结果**：
  - 用替代 schtasks 的 .cmd 合成响应执行生产 -QueryOnly：不存在 exit 0、启用/禁用 exit 3、权限错误 exit 4、未知错误 exit 4；task_migrate_selftest.ps1 → C2_SELFTEST_OK。
  - setup.nsi 静态含 TaskExists == 1 / == 2 与“保留现有任务，不创建、不覆盖”。
- **证据级别**：UNIT（生产 -QueryOnly + 合成响应）/ STATIC；真实任务 XML 前后导出 **NOT_RUN**。

### C2.4（P2）卸载清单 EOF

- **原反例**：1.2.19 的 .shisui-files/.shisui-dirs 无末尾换行，最后一项是 THIRD_PARTY_NOTICES.md / licenses；NSIS 每行固定 StrCpy -2 会截掉最后一项两个字符。
- **修复位置**：installer/uninstall_manifest.ps1（Get-Content 按行读取，天然处理 CRLF/LF/无末尾换行/空行）；setup.nsi 卸载段改调用助手，不再使用固定 -2 解析。
- **生产入口/结果**：
  - 最终归档构建输出 ARCHIVE_MANIFEST_LAST=THIRD_PARTY_NOTICES.md|licenses、ARCHIVE_MANIFEST_EOF=NO_TRAILING_NEWLINE、ARCHIVE_CHECK=OK。
  - uninstall_manifest_selftest.ps1 用无末尾换行清单调用生产助手，末项删除且外来非空目录保留；输出 C2_MANIFEST_SELFTEST_OK。
- **证据级别**：STATIC + 无副作用模拟；真实卸载 NSIS 解析 **NOT_RUN**。

### C3.1（P1）整组产物可恢复、同版本不可覆盖

- **原反例**：Publish-BuildPair 先把旧 setup Move 到 .previous，再备份 manifest；manifest 备份失败时正式位置已无旧包；payload 在验证前被临时构建替换；同版本存在检查与提交无互斥。
- **修复位置**：installer/release_common.ps1（Publish-BuildPair 整组事务、Resolve-ReleaseDist、Test-ReleasePathGuard）；installer/build_release.ps1（staging payload、先校验后提交）；installer/publish_update.ps1（互斥、严格类型、同版本哈希）。
- **实际做法**：
  - 先把旧 setup/manifest/payload 复制到备份目录，任何备份失败在改动正式位置前中止；切换顺序 payload→setup→manifest；失败从备份恢复三件；成功后清理备份。
  - 构建在 Shisui.staging 完成 payload/安装包/清单，归档校验后才整组提交；正式 payload 不再提前替换。
  - 发布用命名 Mutex 覆盖“同版本存在检查 + 复制 + latest.json 切换”；同版本不同哈希拒绝，相同哈希幂等。
  - 清单 source_clean 必须是 bool，setup_size 必须是整型，sha256 必须 64 位 hex；-ExpectedCommit 绑定、构建输入清洁与末尾漂移保留。
- **生产入口/结果**：
  - 隔离失败注入（backup-setup、backup-manifest、payload、switch）：exit=1，旧 setup/manifest/payload 三件 SHA256 均 preserved=True；稳定 HEAD 下 switch 输出 RELEASE_FAILED 且三件恢复。
  - 正向发布：published v1.2.22，签名/内嵌 EXE/清单摘要通过；反例：错误预期提交、篡改清单、同版本不同哈希均 exit 1。
  - 并发：两个隔离发布同时指向同一 updates，一成功一被“同版本不同哈希”拒绝；latest.json sha256 与实际包一致。
- **证据级别**：UNIT/脚本 + 实际构建/归档 + 隔离目录发布。

### C3.2（P2）相对路径与文档

- **修复位置**：installer/release_common.ps1（Resolve-ReleaseDist 用 (Get-Location).ProviderPath 解析相对路径）；README.md；installer/UPDATE_SIGNING.md。
- **结果**：Test-ReleasePathGuard 在 Push-Location 后传入含空格相对路径，断言等于预期绝对路径；同前缀兄弟目录仍拒绝，输出 PATH_GUARD_OK。README/UPDATE_SIGNING 的发布命令已包含必填 -ExpectedCommit 与隔离 -UpdatesDir 说明。
- **C1 回归**：最终归档含 ECharts 5.5.1、zrender 5.6.0、ECharts LICENSE/NOTICE、d3 许可、zrender BSD-3、plist/LICENCE、zopfli/COPYING；ARCHIVE_CHECK=OK，601 个许可证文件；安装后严格版本比较与 Ed25519/SHA256 测试保留并通过。

### A5（P1）供应商入口保留异常证据

- **原反例**：中证当日 peg=0 时，旧解析只 push pe>0 的行，当日被整行抹掉，估值退回 11-17 的旧值并输出正常分位；国债 2026-11-18Tgarbage 先截前 10 位成有效日期，产生 +0.5 价差。
- **修复位置**：src-tauri/src/core/data.rs（parse_csindex_pe_payload、parse_bond10_payload、normalize_supplier_date）；valuation.rs 既有 latest_candidate/latest_evidence 逻辑。
- **实际做法**：日期合法但 PE 缺失/非数字/为 0 写 -1 哨兵保留候选日；valuation 看到最新候选 > 最新有证据 → PE_LATEST_INVALID，较早值只作历史参考；同日冲突仍 PE_VALUE_CONFLICT。国债先 parse_ymd 完整校验再格式化，Tgarbage 被丢弃。
- **生产入口/结果**：固定评估日 2026-11-18、500 条有效历史 + 当日 peg=0，经 parse_csindex_pe_payload → pe_assess：status != Available、reason 含 LATEST_INVALID、pe=None；缺失/非数字/同日冲突/域外 PE 用例通过；bond_payload_rejects_truncated_bad_dates 通过。
- **证据级别**：UNIT（生产解析+估值入口，离线夹具）。

### B3.1（P1）ETF 净值校验和跟踪守卫

- **原反例**：有结构但只有未来/极小净值的响应被缓存成当日可用；指数除息日缺一条行情时，分红日不进入 common，误差从“禁止年化”变成 OK/13.498%；null/非有限值仍被 toFixed。
- **修复位置**：src-tauri/src/core/etf_metrics.rs（validate_nav_response、tracking_assess）；src-tauri/src/main.rs（缓存闭包）；src/app.js（显示守卫）。
- **实际做法**：写缓存前校验身份/代码/日期/未来/极小值；分红数按完整净值窗口（不依赖 common 是否包含除息日）判断；收益/偏离/误差非有限 → TRACKING_NON_FINITE；页面 null/不可用显示缺失，真实 0 才显示 0.00%。
- **生产入口/结果**：validate_nav_response_rejects_future_and_tiny_values、tracking_dividend_with_missing_index_day_still_blocks_error、既有周频/断档/分红/净值滞后/同日指标用例全部通过。
- **证据级别**：UNIT + UI_REAL（详情 ETF 核验块；未调用真实净值接口）。

### B3.2（P1）日报与桌面同一组合覆盖

- **原反例**：技术观察只有 30 条行情时失败，日报组合市值只从 tech.last_close 取价，400 元覆盖变成缺失；日报对绑定指数另读缓存，可能得到与同一快照不同的 PE 结论。
- **修复位置**：src-tauri/src/core/report.rs（HoldingResult.price、portfolio_totals、quotes、review.eval_date、review_index_codes）。
- **实际做法**：行情 250 条只取一次，price 独立于 tech；30 条不足以算技术观察仍可用最后收盘计市值；组合报价与覆盖同源；绑定指数若已在同一 MarketReview 中评估（无论可用/缺失）不再另读缓存；评估日取 review.eval_date。
- **生产入口/结果**：failed_tech_with_quote_still_counts_market_value：30 条、4 元、100 份 → mv=400，failed=1、missing_price=0；既有无报价/回退/同指数聚合/非三大指数/未知代码用例保留。
- **证据级别**：UNIT（report 生产函数）。

### B2（P2）来源记录完整

- **原反例**：软失败项直接跳过，页面/日报看不到失败原因；旧缓存无日期时无法区分未知。
- **修复位置**：src-tauri/src/core/data.rs（SourceStatus.reason、failed_source、各软失败分支）；src/app.js（dataSourcesHtml）；src-tauri/src/core/report.rs（来源表）。
- **实际做法**：成功 reason=OK，回退 CACHE_FALLBACK；PE/国债/两融/股息/ETF/结构分化单项失败均保留 failed_source 与原因；data_date 为空显示未知；页面与日报同时展示成功来源和失败原因。
- **证据级别**：STATIC/UNIT（代码路径与 UI 渲染）；未构造真实供应商失败响应，标注为静态证据。

### A2 / A3 / UX（P1）弹层归属与过期回调

- **原反例**：1920 打开详情侧栏，再开导入，缩到 980 时 resize 只按 detailCode 判断，关闭导入并弹出详情；AI 旧计算返回可能写新弹层；导入保存失败后旧解析回填。
- **修复位置**：src/app.js（state.sheetKind、openSheet/closeSheet、resize 处理器、AI aiAllowed、mergePreview invalidateOcrRun、discipline/closePref 响应守卫、renderHoldings 详情刷新）。
- **实际做法**：
  - 弹层记录 kind（detail/import/edit/ai/update/close）；跨 1280 断点只迁移 detail；导入/编辑/AI 打开时窄化只隐藏背后详情侧栏，不关闭当前工作面。
  - AI 守卫额外要求 sheetKind === "ai"；旧计算返回不写新弹层、不发起新请求。
  - 合并开始即 invalidateOcrRun，作废旧解析代次；保存失败保留预览/错误/重试，恢复控件。
  - 详情模态关闭/Esc 焦点归还触发行；列表刷新时打开的详情按 detailCode 重建，避免旧值。
- **生产入口/结果（最终 exe）**：
  - 1920 详情 510300 → 打开导入 → 缩 980：overlay=true、importTitle=导入持仓、panelHidden=true、detailSheet=false；导入未被详情顶替。
  - 980 详情 → Esc：sheet=false、activeElement 为 DIV[data-hold-code=510300]。
  - 980↔1920 详情保持 510300；1280 侧栏/980 模态按同一代码。
- **证据级别**：UI_REAL + UNIT（Node 版本隔离/AI 守卫既有用例）。

### A2（P2）导入失败后恢复可操作

- **修复位置**：src/app.js（pickAndParseHoldingsFile、runOcr、mergePreview、setImportControlsDisabled、btnHtml）。
- **实际做法**：保存挂起时阻止重选/改预览/清空/关闭；解析晚到丢弃；合并开始作废旧解析；保存失败解除禁用、保留输入/错误/重试；按钮状态/合并守卫/解析回填同一生命周期。
- **结果**：既有 A2 重放（A 挂起、B 确认、C 未确认）保持只落盘 A+B，B 来源/日期正确；Node 35 项通过。
- **证据级别**：UNIT；真实 IPC 失败注入未在 GUI 执行（NOT_RUN）。

### B1（P2）OCR 核对与输入语义

- **原反例**：字段齐全的 OCR 行可直接合并，510300→510388 被保存；未核对行第一次点合并仍可能进入保存；数据日期标签会越过“未知”取后面的首次买入日期；零/负成本被归入“缺成本”。
- **修复位置**：src/app.js（review checkbox、mergePreview、runOcr、meta）、src/holdings-model.js（mergeOcr 人工核对门、空名称保留）、src-tauri/src/core/holdings_import.rs（content_date 相邻绑定）、src/research-model.js（missingCost/costNotUsable）。
- **实际做法**：requires_manual_review 行必须勾选已核对；改动字段重置确认；未核对第一次合并只提示、不写盘；content_date 只接受标签相邻日期，未知即停止；成本缺失与成本<=0 分开计数；空 OCR 名称不覆盖已有名称。
- **生产入口/结果**：
  - 真实 GUI OCR（合成图 510300/3.9/1000、159919/1.05/2000）：识别完成 2 行、2 个复选框、0 勾选；第一次点合并提示“还有 2 行 OCR 结果未逐行核对…”，不保存；勾选后合并成功。
  - Node：B1 OCR manual review gates merge until confirmed、零/负成本、空白成本、日期重放通过。
  - Rust：content_date 相邻字段用例通过；OCR 基线错码 510388 仍记录为 WRONG_CODE，不当作准确。
- **证据级别**：UI_REAL + UNIT。

### A3 / B4 / UX（P2）当前状态、焦点和真实可见区域

- **修复位置**：src/app.js（emptyFocusText、discipline save 重读、closePref catch 守卫、renderHoldings 五行布局）；src/layout.css。
- **实际做法**：总览在加载/失败/信号不完整时显示“技术观察尚未就绪 X/Y”，不再断言数据完整；纪律保存无论是否最新响应都从后端重读当前页面，晚到失败不覆盖新提示；关闭偏好旧失败有 seq 守卫；详情刷新同步当前数据。
- **UI_REAL 实测**：
  - 1280×820 CSS（DPR 1，comfortable，dark）：footer top=792；五行 bottom=538/594/650/706/763，全部 < 792；截图 evidence/ui-real-01-holdings-1280x820-dark.png。
  - 980×820：详情模态；1920×1221：详情侧栏；Esc 焦点回 510300；导入跨断点保留。
  - 125%（forced device scale）：innerWidth 1280、innerHeight 828、DPR 1.25、footer 800、五行 bottom 537/593/649/705/761；截图 ui-real-05-125pct-1280x820-dark.png。
  - 150%：innerWidth 980、innerHeight 820、DPR 1.5；窄窗布局，截图 ui-real-06-150pct-980x820-dark.png。
  - 深色 1280、浅色 1280 总览、OCR 核对截图齐全；最终构建 5d8eb8b 的 1280 首屏复核见 ui-real-09-final4-holdings-1280x820-dark.png。
- **未覆盖**：纯键盘完整 Tab 主流程未逐项截图；以 Esc/焦点与可访问性属性为主要证据。

### 文档

- README.md、installer/UPDATE_SIGNING.md：发布命令加必填 -ExpectedCommit 与隔离 -UpdatesDir。
- DESIGN.md、UX-CONTRACT.md：弹层 kind/断点只迁移 detail、OCR 人工核对、五行以底栏为界。
- 旧 attempt-06 报告与证据未改动。

---

## 三、构建与验证汇总

| 项目 | 结果 |
| --- | --- |
| 版本一致性 check_versions.ps1 | 1.2.22 / 1.2.22.0 通过 |
| cargo clippy --offline --all-targets -- -D warnings | 通过 |
| Rust 测试 | **181 passed, 0 failed, 1 ignored** |
| Node 测试 | **56 passed, 0 failed**（holdings 35 / research 13 / view-guard 8） |
| 安装器自检 | C2_SELFTEST_OK、C2_MANIFEST_SELFTEST_OK、C2_RETIRE_SELFTEST_OK、RELEASE_CHAIN_SELFTEST_OK、PATH_GUARD_OK |
| 最终构建 | RELEASE_OK；BUILD_SOURCE_COMMIT=5d8eb8b；SOURCE_CLEAN=True |
| 归档 | ARCHIVE_CHECK=OK；ARCHIVE_MANIFEST_LAST=THIRD_PARTY_NOTICES.md|licenses；ARCHIVE_MANIFEST_EOF=NO_TRAILING_NEWLINE；601 许可证文件 |
| 发布正向 | published v1.2.22；签名/内嵌 EXE/清单 SHA256 通过 |
| 发布反例 | 错误提交、篡改清单、同版本不同哈希均拒绝 |
| 并发发布 | 一成功一拒绝；latest.json 与实际包 SHA256 一致 |
| 失败注入 | backup-setup/backup-manifest/payload/switch 均 exit=1 且旧三件 preserved=True |

### 最终产物

- 安装包：target/release dist 1222-final4/Shisui-Setup-1.2.22.exe
- 字节数：**24,422,964**
- SHA256：**01a7577f59146f474a4888bbc5f551db9884f7d2dafbdbf9344eabc617e8a023**
- 内嵌主程序 SHA256：be42795f9487cc8e20a45382070bf761c1f8696edbe4775e79cfb050c208e0fc
- 构建清单：build-manifest-1.2.22.json（commit=5d8eb8b，source_clean=true）

---

## 四、NOT_RUN（如实列出）

| 项 | 原因 | 复验方法 |
| --- | --- | --- |
| INSTALL_REAL：新装/原位升级/含空格自选目录/跨目录迁移/静默升级/卸载 | 本机无 Windows Sandbox 或隔离 VM（WindowsSandbox.exe 不存在，启用可选功能需管理员）；禁止宿主真实安装 | 在隔离 Windows Sandbox/VM 执行安装矩阵，保存用户文件前后清单/哈希、旧卸载入口、快捷方式、注册项、任务与用户数据 |
| 真实 1.2.16→1.2.22 跨目录迁移 | 同上；本轮仅用 1.2.16 包 SHA256 与合成目录模拟 | 用该 1.2.16 包在 VM 安装，改选新目录升级，导出前后任务 XML 与旧目录文件清单 |
| 真实计划任务写入/查询 | 同上；本轮用替代 schtasks 的合成响应跑生产 -QueryOnly | 在 VM 创建启用/禁用任务，升级前后导出 XML 对比 |
| 真实供应商失败/缓存回退注入 | 未构造真实 HTTP 200 坏正文与供应商错误响应；B2 失败来源为代码路径/静态证据 | 在测试网络代理下注入坏正文/超时，核对页面与日报同时保留成功来源和失败原因 |
| 生产签名/正式更新目录发布 | 仅允许测试密钥与隔离 updates | 由发布流程在受控环境用生产密钥执行；本轮只验证拒绝/正向/并发路径 |
| 真实 AI 请求 | 避免外发；AI 守卫用生产模块与既有 Node 用例 | 用用户自备测试 Key 在隔离环境调用一次，核对请求体无旧名称/旧观察、旧结果不写新弹层 |
| 纯键盘完整 Tab 主流程 | 未逐项录制；已验 Esc/焦点归还与可访问性属性 | 在真实 WebView2 中用 Tab/Shift+Tab/Enter/Esc 走完导航→持仓→详情→导入 |

## 五、结论

- C2.1/C2.2/C2.3/C2.4、C3.1/C3.2、A5、B3.1/B3.2、B2、A2/A3/B1/UX 均已按反例修复；本地生产入口、最终归档、隔离发布和 UI/OCR/DPI 复验有证据。
- 真实安装/升级/卸载、真实计划任务与真实供应商故障注入未执行，整体状态为 **IMPLEMENTED_WITH_VALIDATION_GAPS**。
- 未推送、未发布、未写正式更新目录；停在本地候选，等待独立复验。
