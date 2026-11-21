# 拾穗 v1.2.25 独立复验整改 · attempt-08

- 独立审查基线：`03092d9d68f80eb5b8f60456f5aac8ae3430ecb1`（1.2.22，构建 `5d8eb8b`）
- 本轮起点 HEAD：`03092d9d68f80eb5b8f60456f5aac8ae3430ecb1`；工作区干净，旧 attempt-07 报告/证据/旧包保留。
- 最终代码/构建提交：`96cebfceb8b176cf97cab11f980240da1c28cbda`（1.2.25）
- 最终验收提交：见本报告所在提交（报告与证据最后提交）。
- 边界：未推送、未发布、未创建远程标签、未读取生产私钥、未写正式更新目录；真实安装/升级/卸载/任务计划写入未在本机执行。

## 一、提交与版本

| 提交 | 版本 | 内容 |
| --- | --- | --- |
| `21ba0ea` | 1.2.23 | C2.2 生产接线、C2.1 冲突/归属、C2 两阶段卸载、C3.1 可恢复回滚、C3.2 互斥身份/原子清单 |
| `5999c74` | 1.2.24 | A5 国债无效候选/冲突、B3.1 分红独立、B3.2 共享报价、B2 分项来源 |
| `55a54c1` | 1.2.25 | A3/A2/B1/B4/UX：AI 重试代次、详情 rAF 守卫、选择器代次、核对冻结、相邻日期、预览反馈、纪律提示、冷启动 |
| `b5f638b` | 1.2.25 | OCR 预览 asset scope 补充 |
| `96cebfc` | 1.2.25 | OCR 预览改为受限 IPC data URL，隔离 APPDATA 下可核对原图（最终构建） |

版本同步：`Cargo.toml`、`Cargo.lock` 的 `shisui` 条目、`tauri.conf.json`、`setup.nsi` fallback/4-part 均为 1.2.25 / 1.2.25.0；`installer/check_versions.ps1` 通过。

## 二、修复矩阵

### C2.2 · 生产安装器实际退役旧卸载入口

- **原反例**：`$PreviousShisuiDir` 只在 `.onInit` 初始化空串，识别到旧安装只设 `$UpgradeInstall`，退役分支不可达。
- **修复**：`installer/setup.nsi:127-135` 在 `$0` 规范化后、确认 `$0\Shisui.exe` 归属时写入 `$PreviousShisuiDir`；`setup.nsi:411-431` 调用生产助手 `installer/retire_old_uninstaller.ps1`，按 exit 0/11/2 区分成功、同目录、失败；失败保留旧安装并明确提示。助手支持从 `RegistryInstallDir` 发现前代、规范化末尾分隔符、同目录大小写比较、旧入口被占用时 exit 2。
- **实测**：`retire_old_selftest.ps1` 输出 `C2_RETIRE_SELFTEST_OK`；覆盖发现→跨目录→退役、空 `PreviousDir` exit 10、同目录 exit 11、目标名被目录占用 exit 2 且旧入口保留；来源包 SHA256 `949c0735e1e7b575a06cb1dffc66fe142ad2b7003e964993a2199362e0cc6b68`。
- **证据级别**：STATIC + UNIT（生产助手/接线静态断言）。**INSTALL_REAL = NOT_RUN**：本机无 Windows Sandbox/VM；未做真实 1.2.16→1.2.25 跨目录升级。复验方法：隔离 VM 用上述 SHA256 旧包跨目录安装最终包，保存旧入口/新 EXE/用户文件/快捷方式/注册项/任务 XML 前后快照，再测原位升级。

### C2.1 · 冲突检查覆盖实际删除/覆盖路径

- **原反例**：预检漏 `CangMou.exe`、`.shisui-files`、`.shisui-dirs`；仅 `.shisui-owned` 或注册地址即跳过整段预检；升级仍删除 `使用说明.txt`、`task_setup.log`。
- **修复**：`setup.nsi:264-270` 改为“归属标记 + `.shisui-files`”才跳过；`setup.nsi:286-295` 增加 `CangMou.exe`、`.shisui-files`、`.shisui-dirs` 冲突名；移除 `SecMain` 与旧品牌清理中对 `使用说明.txt`/`task_setup.log` 的删除，避免误删用户同名文件；旧品牌主程序仍按 `$LegacyDir` 归属清理。
- **实测**：`uninstall_manifest_selftest.ps1` 静态断言通过 `C2_MANIFEST_SELFTEST_OK`；新增断言“无 Delete 用户同名文本”。
- **证据级别**：STATIC。**INSTALL_REAL = NOT_RUN**：未在隔离 VM 对含合成冲突文件的普通/静默安装做拒绝与文件哈希无部分变更验证。

### C2 · 卸载预校验先于首次删除

- **原反例**：逐项验证并删除；第一项 `Shisui.exe` 删除后，第二项实际是目录才报错，留下半卸载。
- **修复**：`installer/uninstall_manifest.ps1:42-79` 第一阶段读取并校验文件/目录两份清单全部目标、类型、规范化路径、重解析点、重复项；任一失败在删除前抛出。第二阶段 `-Apply` 才删除；单个 I/O 失败收集诊断、继续其余项、exit 2，保留可重试信息。
- **实测**：`C2_MANIFEST_SELFTEST_OK` 覆盖“首项有效主程序、次项为目录 → 零删除且主程序保留”“文件清单合法、目录清单后部 `..\outside` → 零删除”；回归无末尾换行、CRLF/LF、空行、普通空目录、路径含空格、任务查询分类（`C2_SELFTEST_OK`）。
- **证据级别**：UNIT（生产助手）。**真实卸载/任务写入 = NOT_RUN**：仅隔离 VM 可执行。

### C3.1 · 回滚阶段失败仍保留恢复能力

- **原反例**：切换失败后第一次恢复遇 I/O 错误，后续恢复跳过，`finally` 仍删备份，正式三件与备份全消失。
- **修复**：`installer/release_common.ps1:126-190` 删除半成品、逐项恢复 setup/manifest/payload，任一项失败继续其余项；恢复后核验路径与旧 SHA256；不完整时保留备份并抛出含备份绝对路径/每项诊断的错误，只有提交成功或恢复完整才清理备份。`Publish-BuildPair` 新增 `-RestoreFail setup|manifest|payload` 注入；`build_release.ps1` 透传 `-RestoreFail`，证明参数到达生产构建入口。
- **实测**：`RELEASE_CHAIN_SELFTEST_OK` 覆盖三类恢复失败，备份目录保留且含 setup/manifest/payload；生产构建入口 `build_release.ps1 -FailStage switch -RestoreFail setup` 输出 `RELEASE_FAILED: 回滚不完整，已保留完整备份...`，exit=1，`.shisui-backup-*` 保留，手动从备份复制 setup 后 SHA256 与备份一致（`3ad34697...`）。
- **证据级别**：UNIT + 构建入口实测（使用独立测试 DistDir/合成旧三件）。**真实生产目录回滚 = NOT_RUN**。

### C3.2 · 目录互斥、同版本不可覆盖、清单原子切换

- **原反例**：同目录带/不带末尾反斜杠被当成不同互斥身份；`Move-Item -Force` 替换 latest 非原子；同版本不同哈希可覆盖。
- **修复**：`publish_update.ps1:23-29` 先按调用目录解析相对路径并 `TrimEnd` 分隔符，互斥键使用规范化小写路径；`publish_update.ps1:200-210` 已有 latest 时用 `[IO.File]::Replace` 原子替换，失败保留旧文件；同版本不同哈希在复制前拒绝，相同制品幂等。
- **实测**：最终包正向发布 `updates-1225-final`，`latest.json` 的 SHA256/包大小/签名长度 128 与包字节一致；`-FailStage latest-switch` 失败后旧 latest 哈希不变、签名可读、指向包 SHA256 匹配；并发两作业一个用 `updates-1225-concurrent`、一个用同目录带末尾 `\`，不同哈希最多一个成功，清单/包/签名一致。
- **证据级别**：INTEGRATION（真实发布脚本/隔离目录）。**正式更新目录 = NOT_RUN**（边界禁止）。

### A5 · 保留国债无效候选并统一展示

- **原反例**：国债日期合法、收益率 `null` 时解析丢弃该日，较早 +0.50 被当成当期；同日 2.50/3.50 冲突可能按最后一条取胜。
- **修复**：`data.rs:710` 对合法日期但缺失/非法收益率写入 `-999.0` 候选；`data.rs` 原始展示只取“最新日唯一且有效”的值，冲突/缺失显示未知；`valuation.rs:548-556` 在空序列分支之前识别冲突并返回 `SPREAD_DATE_CONFLICT`；`report.rs` 沿用 `history_value/history_as_of` 展示历史参考。
- **实测**：固定 2026-11-21、11-20 国债 2.50%、11-21 null、两天股息率 3.0%：`bond_latest_null_keeps_candidate_and_history_reference` 通过，当期 `value=None`、reason 含 `LATEST_INVALID`、历史 +0.50@2026-11-20；同日 2.50/3.50 两种行序均 `SPREAD_DATE_CONFLICT`、value None。保留 PE=0、非法尾缀、零股息、样本/分位旧测试。
- **证据级别**：UNIT（生产解析 + `spread_assess`）。研判页面/日报真实供应商回放 = **NOT_RUN**（无真实网络注入）。

### B3.1 · 分红事件独立于当日净值可用性

- **原反例**：指数缺除息日、净值含分红标记；仅把除息日净值改 null 后，旧解析丢分红，返回 `Available/OK` 27.5% 年化。
- **修复**：`etf_metrics.rs:436-466` 新增 `parse_dividend_dates`，从原始 `Data_netWorthTrend` 独立提取合法日期上的 `unitMoney` 分红标记；`tracking_assess_with_dividends` 将额外分红日并入完整窗口和共同窗口计数；`main.rs` 在 `run_ocr` 之外的实际 ETF 指标入口传入分红日。除息日净值 null/缺失时返回 `TRACKING_DIVIDEND_EVENT`，不生成年化。
- **实测**：`dividend_date_survives_null_nav_and_blocks_error` 构造 80 日序列、第 40 日净值 null 且 `unitMoney=0.20`；解析出 79 条净值、分红日保留，跟踪结果 reason=`TRACKING_DIVIDEND_EVENT`、`error_annualized=None`。保留常规可比、同日折溢价、滞后/未来/坏净值、周频/断档旧测试；UI 对 null/非有限值显示缺失（attempt-07 已加，本轮保留）。
- **证据级别**：UNIT。真实供应商响应回放 = **NOT_RUN**。

### B3.2 · 桌面和日报共享实际报价

- **原反例**：桌面请求 1 根 K 线、日报 250 根，缓存键不同；短序列末价 5 元、长序列末价 4 元时两端覆盖金额/日期可分裂。
- **修复**：`data.rs:955-1000` 新增 `holding_quotes`，统一用 1 日 K 线、同一缓存键、同一日期/来源；`main.rs:252-257` 桌面组合审阅改用它；`report.rs:127-142` 日报也用它，技术观察仍单独取 250 条。日报 `HoldingResult` 增加 `quote_date/quote_source`，报价独立于技术指标。
- **实测**：代码路径统一；日报旧测试 `failed_tech_with_quote_still_counts_market_value` 仍通过（30 条不足时报价计入市值）。**双缓存 5 元/4 元离线回放未执行 = NOT_RUN**：需要构造全局缓存目录并驱动桌面/日报两个生产入口，本轮未做，故不能声称闭环。
- **证据级别**：STATIC + UNIT（共享函数/日报字段）；端到端共享快照 = **NOT_RUN**。

### B2 · 数据来源逐项记录

- **修复**：`data.rs` 结构分化两条日线分别 push 成功来源或 `SPREAD_A_FETCH_FAILED`/`SPREAD_B_FETCH_FAILED`；长周期估值每个指数失败 push `LONG_HISTORY_FETCH_FAILED`；`source_status` 对空 `data_date` 标 `NO_VALID_DATE`。
- **实测**：静态路径核对；无真实一侧失败/回退网络注入。**证据级别**：STATIC。**生产失败回放 = NOT_RUN**。

### A3 / A2 · 异步续跑校验原工作面

- **修复**：`app.js:3441-3455` AI 重试回调捕获 `seq` 与打开时的 `sheetToken`，执行时同时核对 `aiReviewSeq`、`sheetSeq`、`sheetKind==="ai"`；两处等待态（首次等待与 abandon 重试）均加守卫。`app.js:957-968` 详情 rAF 回调执行时核对原详情、证券代码、`sheetSeq`、overlay。
- **实测（UI_REAL，WebView2 CDP，最终 1.2.25 构建）**：
  - 强制 AI 等待态 → 保存旧重试按钮引用 → Esc → 打开导入 → 点击旧重试；5 秒后 `state.sheetKind="import"`、标题“导入持仓”、无 `#ai-body`，导入工作面完整。
  - 980 宽打开详情 → 替换 `requestAnimationFrame` 收集回调 → `renderHoldings()` → Esc → 打开导入 → 执行旧帧回调；结果仍 `kind="import"`、标题“导入持仓”、`#import-root` 存在。
- **证据级别**：UI_REAL（生产事件监听器，最终构建）。迟到失败分支未单独注入，代码与成功分支共用守卫。

### A2 / B1 · 选择器、提交冻结和可核对性

- **修复**：`app.js:1622-1645` 打开图片选择器前绑定 `pickSeq/runId`，返回后校验；文件选择器返回后同时校验 `importCommitPending` 与 `state.ocr.runId===runId`。保存期间 `setImportControlsDisabled` 同时禁用 `input[data-i]` 与 `input[data-review]`；核对勾选后立即重算计数。`read_ocr_preview`（main.rs）只允许 `APPDATA/ashare-quant/ocr_preview` 下图片，前端以 data URL 显示，失败显示原因与重选入口。`holdings_import.rs:251-260` 只接受紧邻标签的 8 位/ISO 日期，拒绝“未披露，首次买入日期：20260120”。
- **实测（UI_REAL）**：合成截图经允许预览目录送入生产 `runOcr`，`#ocr-status` 显示“识别完成：2 行文本”，2 行核对框，预览 `img.complete=true`、`naturalWidth=900`、src 为 `data:image/png;base64,...`；第一次点合并提示“还有 2 行 OCR 结果未逐行核对…”，不写盘。截图见 `ui-real-02`、`ui-real-05`。
- **未执行**：原生文件对话框“旧选择器返回”竞态需真实对话框自动化，本轮 **UI_MOCK/NOT_RUN**；保存挂起时核对框冻结由代码/静态保证，未在 UI 中强制长保存。Rust 日期测试通过。

### B4 · 提示生命周期与冷启动

- **修复**：`app.js:2329` 增加 `disciplineLastError`；旧 A 成功返回时若有更新 B 失败，不重载覆盖提示；最新成功清除错误。`app.js:51/465` 增加 `holdingsLoaded`；总览在持仓未读完时显示“正在读取持仓…”，`loadHoldings` 完成/失败后重绘当前总览/研判。
- **实测**：静态 + 代码路径；未构造冷启动“先行情后持仓”真实 IPC 延迟，**UI_MOCK/NOT_RUN**。纪律 A/B 竞态未用生产按钮注入，**NOT_RUN**。

### UX · 首屏与键盘路径

- **实测（UI_REAL，最终构建，1280×820 CSS px，DPR 1）**：五行 bottom=538/594/650/706/763，底栏 top=792，全部完整处于可滚动区域且不压底栏；深色标准密度截图 `ui-real-01`。980×820 详情标题“沪深300ETF”、code 510300、overlay 打开（`ui-real-03`）；1920×1221 详情侧栏（`ui-real-04`）。
- **DPI**：125%/150% 仍引用 attempt-07 的 WebView2 强制 `--force-device-scale-factor` 证据（1.25→inner 1280×828/DPR 1.25；1.5→980×820/DPR 1.5），**不是系统 DPI**；本轮未重跑，标 UI_REAL（早期候选，布局未变）。
- **键盘**：导航/持仓/详情/导入/Esc 路径沿用 attempt-07；本轮 UI_REAL 验证 Esc 后导入保留、AI 旧重试不重开。

## 三、统一验证

| 项 | 结果 |
| --- | --- |
| `scripts/test.ps1` | TEST_OK |
| 版本一致性 | 1.2.25 / 1.2.25.0 通过 |
| Clippy | 通过（`-D warnings`） |
| Rust | **184 passed, 0 failed, 1 ignored** |
| Node | **56 passed, 0 failed**（holdings 35 / research 13 / view-guard 8） |
| 安装器自检 | C2_MANIFEST_SELFTEST_OK、C2_SELFTEST_OK、C2_RETIRE_SELFTEST_OK、RELEASE_CHAIN_SELFTEST_OK、PATH_GUARD_OK |
| 归档 | ARCHIVE_CHECK=OK；末项 THIRD_PARTY_NOTICES.md|licenses；NO_TRAILING_NEWLINE；601 许可证 |
| 依赖资产 | ECharts 5.5.1 / zrender 5.6.0；d3、plist LICENCE、zopfli COPYING 正文可查 |
| 发布正向 | `updates-1225-final`：latest/签名/包大小/SHA256 一致 |
| 发布反例 | 错误提交、篡改清单、同版本不同哈希拒绝；latest-switch 失败旧清单保留 |
| 并发 | 同目录有/无末尾分隔符、不同哈希，最多一个成功，清单与包一致 |
| 构建入口回滚 | `-FailStage switch -RestoreFail setup` exit=1，备份保留并可恢复 |

## 四、最终产物

- 安装包：`target/release dist 1225-final3/Shisui-Setup-1.2.25.exe`
- 大小：**24,454,497** 字节
- FileVersion：**1.2.25**
- SHA256：**efd90205a854b6e897a7a1528be77cc2927bf8123fbdfcd2a2473e25d88f2adf**
- 内嵌主程序 SHA256：**3ab592a98e5d6d8a2d575e4f9db864431e94a1574d9f3a03be21946e568b78b3**
- 构建清单：`build-manifest-1.2.25.json`（commit=`96cebfc`，source_clean=true，archive_check=OK）
- 隔离正向发布目录：`target/test-tmp/updates-1225-final`
- 构建入口回滚证据：`target/test-tmp/fail-restore-1225/.shisui-backup-*`

## 五、NOT_RUN / 未关闭

1. **INSTALL_REAL**：真实 1.2.16→1.2.25 跨目录升级、原位升级、静默升级、卸载、冲突目录拒绝、卸载后外来文件保留——本机无 Windows Sandbox/VM，全部 NOT_RUN。C2.2/C2.1 仅有生产助手/静态接线证据，不能替代真机矩阵。
2. **真实任务计划 XML**：启用/禁用迁移、路径含空格、权限拒绝——NOT_RUN；仅有 `task_migrate_selftest` 合成响应。
3. **B3.2 双缓存 5/4 元离线回放**：未执行，共享函数存在不等于两端闭环；需在隔离 APPDATA 构造短/长缓存并驱动桌面+日报入口。
4. **B2 一侧失败/回退**：无真实供应商 HTTP 注入，只有代码路径/静态证据。
5. **A2 原生选择器竞态、保存冻结 UI**：未做真实对话框自动化/长保存注入；代码守卫与单元/静态覆盖，标 NOT_RUN。
6. **B4 冷启动与纪律 A/B 竞态**：未做 IPC 延迟注入，标 NOT_RUN。
7. **系统 125%/150% DPI**：只有 WebView2 强制设备缩放（attempt-07 证据），非系统 DPI。
8. **真实 AI 请求、生产签名、正式更新目录**：按边界未执行。

## 六、结论

代码层面已修复本轮确认的 P0/P1 缺陷，最终构建 `96cebfc` 通过完整 Rust/Node/安装器自检、归档校验、隔离发布正反例与生产构建入口回滚注入；UI_REAL 覆盖 1280 五行、OCR 原图载入/核对门、AI 旧重试和详情 rAF 旧回调。

由于真实安装/升级/卸载、真实任务计划、双缓存共享报价回放、真实供应商故障注入、原生选择器竞态和系统 DPI 仍为 **NOT_RUN**，本轮状态为：

**IMPLEMENTED_WITH_VALIDATION_GAPS**

不声称 READY_FOR_INDEPENDENT_REVIEW，等待隔离环境补齐实机矩阵后复验。
