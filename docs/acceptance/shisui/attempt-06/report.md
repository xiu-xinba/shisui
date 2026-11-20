# 拾穗 / Shisui 整改报告 · attempt-06（v1.2.19）

- **审查基线**：cda933ad52d187188e249f28b161c19b6de8256d（v1.2.16；开工时 HEAD 与工作区均与基线一致，无漂移）
- **实际开始提交**：cda933a
- **最终代码/构建提交**：4de80cb（docs(attempt-06) 证据提交；其后无代码改动）
- **最终验收提交**：本报告所在提交（可用 git log -1 -- docs/acceptance/shisui/attempt-06/report.md 取得）
- **版本链**：1.2.16 → **1.2.17**（安装/许可/发布链）→ **1.2.18**（持仓版本/估值/数据完整性）→ **1.2.19**（导入/OCR/布局/文档）
- **分支 / 工作区**：main（本地，未 push）；报告与截图提交后 clean
- **实施者自评**：**IMPLEMENTED_WITH_VALIDATION_GAPS**
  - 代码与本地可执行验证完成；INSTALL_REAL（真实安装/升级/卸载/任务迁移）与 125%/150% 显示缩放仍为 NOT_RUN，未伪造。
- **边界遵守**：未推送、未发布、未创建远程标签、未写正式更新目录、未更换生产公钥；发布验证只用本机测试密钥（与内置公钥匹配）与隔离 updates 目录；GUI 使用合成持仓、独立 APPDATA/LOCALAPPDATA/WebView2 数据目录；未调用真实 AI 接口。
- **纯清理**：本轮无删除文件型纯清理提交；attempt-05 报告与截图原样保留。

---

## 一、提交与版本

| 提交 | 版本 | 内容 |
| --- | --- | --- |
| 579c139 | 1.2.17 | C1/C2/C3：安装清单卸载与归属、目录冲突预检、任务查询状态、ECharts 5.5.1/zrender 5.6.0 许可、构建/发布事务、严格安装后版本 |
| acf11b8 | 1.2.18 | A3/A5/B2/B3/B4：有效信号版本入口、最新候选日估值冲突、请求级缓存策略与来源、ETF 净值完整性/跟踪守卫、偏好写锁 |
| fbd2c27 | 1.2.19 | A2/B1/UX/文档：导入冻结与失败恢复、快照日期语义、成本边界、OCR 人工核对、首屏/详情布局、规则与说明同步 |
| 60ad04f | 1.2.19 | UX 跟随修复：详情跨 1280 CSS px 断点保持同一证券上下文 |
| a75f71f | 1.2.19 | C3 健壮性：预检失败时临时路径未初始化会掩盖真实错误 |
| d4058c5 | 1.2.19 | UX：关闭详情模态后焦点归还触发行 |
| 4de80cb | 1.2.19 | attempt-06 UI 证据截图（构建提交） |

> 说明：src/app.js 是单文件，A2/B1/UX 的前端改动与 A3 一起进入 acf11b8/fbd2c27 之后的跟进提交；本报告按行为项映射，不按文件切分。

---

## 二、逐项整改

### C2（P0）卸载范围与安装归属

- **原反例**：卸载器对 $INSTDIR\assets、$INSTDIR\licenses 和 $INSTDIR 递归删除；.shisui-owned 标记被当作整目录删除授权；自选目录同名文件会被覆盖；旧目录卸载会删除当前安装的快捷方式/任务/注册项/运行数据。
- **代码位置**：installer/setup.nsi（Section "Uninstall"、CheckInstallDirConflict、SecMain）；installer/build_release.ps1 生成 install-files.txt/install-dirs.txt。
- **修复**：
  - 安装时生成并安装 .shisui-files / .shisui-dirs 清单；卸载器逐文件删除清单内文件，再按深度倒序 RMDir（非递归）只删空目录；清单行拒绝绝对路径/..。
  - 删除所有 RMDir /r "$INSTDIR..."；标记只用于识别归属，不授权递归删除。
  - .onVerifyInstDir + SecMain 冲突预检：注册表 InstallLocation、Software\Shisui\InstallDir、归属标记、旧品牌目录视为本产品；否则目标目录已有 Shisui.exe/README/THIRD_PARTY_NOTICES/daily_report/Uninstall/assets/licenses 时中止（静默安装 SetErrorLevel 2）。
  - 卸载前读 InstallLocation 判定 $OwnedInstall：只有指向本目录才删除快捷方式、计划任务、注册项和 WebView2 运行数据；否则只删本目录自有文件。
  - 旧品牌遗留目录只清理已知旧文件并 RMDir 空目录；持仓/设置/报告 %APPDATA%\ashare-quant 永不删除。
- **正负对照**：installer/uninstall_manifest_selftest.ps1 构造“自有文件 + 用户后放文件 + assets/licenses 外来文件”，模拟清单卸载后断言自有文件删除、外来/用户文件保留、非空目录保留；断言 setup.nsi 不含 RMDir /r "$INSTDIR" 等、包含清单/归属/冲突检查。输出：C2_MANIFEST_SELFTEST_OK。
- **证据级别**：STATIC + 只读模拟（非 INSTALL_REAL）。

### C2（P1）计划任务迁移与失败报告

- **原反例**：查询失败与“任务不存在”都按不存在处理，随后可能 /Create /F 覆盖已有任务；带引号路径、缺 <Arguments>、原路径已正确等样本未被区分；迁移失败不可见。
- **代码位置**：installer/task_migrate.ps1、installer/setup.nsi（.onInit、MigrateDailyTask、SecDaily）。
- **修复**：
  - 新增 -QueryOnly：0=不存在、3=存在（含禁用）、4=查询失败；.onInit 用 PowerShell 查询，失败置 TaskExists=2。
  - SecDaily：TaskExists=2 时保留任务、不创建/不覆盖；MigrateDailyTask 明确打印 exit 0/3/6/4/其他。
  - 迁移只改指向 Shisui.exe/CangMou.exe 的 Exec：去引号、支持含空格路径；Arguments 缺失/空补 --report，已有参数保留；触发器/时间/Enabled 原样保留。
  - 原生命令 stderr/退出码/异常处理：Read-TaskXml 捕获异常与 $LASTEXITCODE，Get-QueryClassification 区分 not_found/failed。
- **正负对照**：installer/task_migrate_selftest.ps1 覆盖无引号、带引号含空格、缺 Arguments、已正确、非本程序任务、查询分类；输出 C2_SELFTEST_OK。
- **证据级别**：UNIT（合成 XML）/ STATIC；真实任务迁移前后导出 **NOT_RUN**（无隔离 VM）。

### C1（P1）实际随包版本与许可证

- **原反例**：bundle 导出 ECharts 5.5.1、zrender 5.6.0，旧正则取到第一个 version:"5.6.0"，把 ECharts 误记成 5.6.0；zrender 被误标 Apache-2.0；d3 派生许可缺失；plist 的 LICENCE、zopfli 的 COPYING 未被识别。
- **代码位置**：installer/build_release.ps1、THIRD_PARTY_NOTICES.md、licenses/、src/vendor/echarts.min.js。
- **修复**：
  - 从 UMD 导出 .version="5.5.1" 取 ECharts 版本；从 dependencies={zrender:"5.6.0"} 取 zrender 版本；两者写入构建清单并核对 notices 文案。
  - 新增 licenses/ECharts-LICENSE-5.5.1.txt、ECharts-NOTICE.txt、ECharts-LICENSE-d3.txt、zrender-LICENSE-5.6.0.txt；构建检查正文关键行（Apache 2.0 / Apache ECharts / Mike Bostock / BSD 3-Clause / Baidu Inc.）。
  - 依赖图改用 cargo metadata --filter-platform x86_64-pc-windows-msvc；优先 license_file，识别 LICEN[CS]E/COPYING/COPYRIGHT/NOTICE/UNLICENSE；清单分 [shipped] / [declared-only] / [build-only]。
  - 已知漏项：plist-1.10.3/LICENCE、zopfli-0.8.4/COPYING 已随包复制。
  - 构建后用 7z 解包临时安装包，核对 Shisui.exe 与代表性许可证文件 SHA256；输出 ARCHIVE_CHECK=OK。
- **实际输出**：ECharts 5.5.1 / zrender 5.6.0；随包 crate 330（321 附正文，9 仅有 SPDX 声明）；仅构建 19；归档内许可证文件 601；ARCHIVE_CHECK=OK。9 个 declared-only：alloc-stdlib、profiling、profiling-procmacros、selectors、simd_helpers、webview2-com、webview2-com-macros、webview2-com-sys、zune-inflate（清单逐条注明“正文未随包，按 crates.io 许可证页核对”）。
- **证据级别**：STATIC + 构建/归档实际检查。

### C3（P1）旧包可用性与构建溯源

- **原反例**：构建在打标/写清单/切换完成前就覆盖同名安装包；任一步失败后旧包与旧清单可能错配；发布可被同版本不同哈希覆盖；路径边界用 StartsWith，同前缀兄弟目录可绕过；发布未显式绑定预期提交。
- **代码位置**：installer/build_release.ps1、installer/publish_update.ps1、installer/release_common.ps1。
- **修复**：
  - 构建开始固定 git rev-parse HEAD 并要求工作区干净；结束前再次核对 HEAD 未漂移；清单记录 build_source_commit / source_clean。
  - 临时包完成版本、内嵌 EXE、归档许可正文、哈希/字节数检查后，才 Publish-BuildPair 成对提交；失败时删除新文件并恢复 .previous 旧包/旧清单。
  - Assert-PathInside 以“根目录 + 分隔符”比较，拒绝同前缀兄弟目录；build/publish 统一 Resolve-ReleaseDist 绝对路径。
  - 发布必须 -ExpectedCommit，校验版本/名称/字节数/摘要/内嵌 EXE/payload 摘要/source_clean/archive_check；更新目录已有同版本不同哈希时拒绝覆盖；latest.json 先写 staging 再原子移动。
- **失败注入**（隔离 target/test-tmp/fail-inject，旧包/旧清单 SHA 前后对照）：
  - prereq、cargo、nsis、tag、manifest、switch 六个阶段全部 exit=1 且 preserved=True；旧包 SHA cde70e0d…、旧清单 SHA 1f450c9c… 前后一致。
- **发布正负用例**（隔离 updates-1219-final）：
  - 正向：published v1.2.19，PUBLISHED_COMMIT=4de80cbc…，签名生成并自检通过。
  - 反例：错误预期提交 → 拒绝；篡改清单 SHA → 拒绝；同版本不同哈希 → 拒绝。
- **证据级别**：UNIT/脚本 + 实际构建/归档 + 隔离目录发布。

### C3（P2）安装后严格版本核对

- **原反例**：旧实现按段截取前导数字并补 0，1.2.16-rc、1.2.16.invalid、1.2.16.0.1 被误判为等于 1.2.16。
- **代码位置**：src-tauri/src/core/update.rs 的 PS_VERSION_CHECK。
- **修复**：ConvertTo-VersionParts 只接受 ^\d+\.\d+\.\d+(\.\d+)?$，四段时第四段必须为 0；其余返回 null 并抛错。
- **正负对照**：installed_version_check_matches_normalized_semantics 用真实 Windows PowerShell 5.1 运行同一份 const：1.2.16/1.2.16.0/ 1.2.16.0 通过；-rc、.invalid、.0.1、.1、1.2.160.0、v1.2.16、空串拒绝。Ed25519 清单验签与 SHA256 校验测试保留。
- **证据级别**：UNIT（真实 PowerShell）。

### A3（P1）同一持仓版本贯穿页面与 AI

- **原反例**：rev1 有 510300 和旧名称 510500；rev2 删除 510300、编辑同代码 510500。总览/列表/详情/合计/AI 仍可能使用旧信号（旧代码或旧名称）。
- **代码位置**：src/research-model.js（effectiveSignals、buildAiPrompt 的 revs 参数）、src/view-guard.js（aiResultAllowed）、src/app.js（effectiveSignals 使用、AI 配置/请求/返回守卫）。
- **修复**：
  - 所有现行持仓结论只经 RM.effectiveSignals(signals, signalsRev, holdingsRev)；不一致返回空数组；总览关注、列表/排序、详情/图表、组合汇总、模板、AI 请求均改走该入口。
  - AI 打开、get_ai_config 返回、发送前、ai_chat 返回、异常分支统一用 VM.aiResultAllowed（请求代次 + revAtOpen === holdingsRev + signalsRev === holdingsRev + 节点连接）。
  - 信号/持仓不一致时显示等待/重试状态，不展示旧指标；版本或弹层作废时退出加载状态。
- **正负对照（Node，生产模块）**：
  - A3 effectiveSignals only accepts signalsRev === holdingsRev
  - A3 replays rev1 success/failure and rev2 edit: no old name or old observation leaves（rev1 信号在 rev2 下为空；buildAiPrompt blocked；rev2 正常请求只含 510500 新名称/新观察，无 510300、旧名称、旧观察）
  - A3 aiResultAllowed drops late config/AI responses after holdings or signals change
- **UI_REAL**：GUI 持仓/详情/AI 入口可见；AI 请求未调用真实接口（避免外发）。
- **证据级别**：UNIT + UI_REAL（页面渲染；AI 出站用生产构造函数断言，未真实发送）。

### A5（P1）最新估值冲突、日期与数字边界

- **原反例**：11-18 股息率 3%/5% 冲突、同日国债 2.5%、11-17 历史 +0.5；旧实现剔除冲突日后退回 11-17，输出 Available/OK +0.5；PE 最新日冲突后下一日 10001 把冲突掩盖成正常；2026-11-18Tgarbage、xx2026oo11zz18 被误接受；PE=0/极小值进入 100/PE。
- **代码位置**：src-tauri/src/core/valuation.rs（sanitize_series、pe_assess、spread_assess、parse_ymd）、src-tauri/src/core/holdings_import.rs（content_date）、src/app.js/report.rs 消费者。
- **修复**：
  - Sanitized 保留 candidate_dates 与 latest_evidence；SpreadAssess 新增 history_value/history_as_of。最新共同候选日冲突 → SPREAD_DATE_CONFLICT，当期 value 为空，较早合法值单列历史参考；最新候选日无有效值 → SPREAD_LATEST_INVALID；派生值非有限/超 ±1000 → SPREAD_DERIVED_INVALID。
  - PE：最新有证据日冲突 → PE_VALUE_CONFLICT；最新候选日仅域外值 → PE_LATEST_INVALID；下一日域外值不改变 latest_evidence。
  - PE_MIN=0.01，拒绝 0 与极小正值；派生值有限性检查；股息率 0 仍有效。
  - parse_ymd 只接受严格 ISO 日期 + 完整 HH:MM[:SS[.f]]，或独立连续 8 位数字；拒绝尾随垃圾/分散数字/非法日历日；评估日边界由清洗过滤。
- **正负对照**：spread_latest_conflict_is_unavailable_with_history_reference（交换行顺序一致、value=None、history=+0.5/11-17）；pe_next_day_out_of_domain_does_not_mask_conflict；earnings_spread_rejects_tiny_pe_derived_values；parse_ymd_rejects_scattered_digits_and_bad_time_suffix；既有 5 年/500 样本/并列 0.5/30%-70% 测试保留。
- **消费端**：研判页股债差显示历史参考；日报价差行追加历史参考；AI 证据来自同一 MarketReview。
- **证据级别**：UNIT + UI_REAL（研判页/日报消费路径；未构造真实数据源冲突）。

### B3（P1）ETF 折溢价、跟踪指标与分项降级

- **原反例**：缺时间戳净值行被当作 1970；HTTP 200 错误正文覆盖好缓存；净值滞后/同日过期仍 Available/OK；每 7 天一条 60 条被年化成日频误差；分红窗口仍输出误差；指数失败时整个 ETF 档案丢失；日报只按三大指数评估。
- **代码位置**：src-tauri/src/core/etf_metrics.rs、src-tauri/src/main.rs（get_etf_metrics）、src-tauri/src/core/data.rs（cached_json_checked）、src-tauri/src/core/report.rs、src/app.js。
- **修复**：
  - parse_nav_response 校验 fS_code/fS_name；parse_nav_series 跳过缺时间戳/非法时间戳/非有限非正值（不默认 1970），同日冲突拒绝整份响应；校验通过才缓存。
  - cached_json_checked 对当日缓存/新抓取/旧回退都校验；坏正文不写入、不覆盖好缓存。
  - premium_assess(..., eval)：未来同日 → FUTURE_DATA；同日过期 → DATA_STALE；净值滞后 → NAV_LAGS_CLOSE；净值 < MIN_NAV → NAV_INVALID；仅同日合格时 Available。
  - tracking_assess(..., eval)：分红窗口 → TRACKING_DIVIDEND_EVENT；断档 → TRACKING_DATE_GAP；中位间隔>4 或跳过指数交易日 → TRACKING_NOT_ADJACENT；样本<30 → TRACKING_SAMPLE_INSUFFICIENT；均停止年化误差，偏离保留并标注。
  - EtfMetrics 新增 nav_source/quote_source/index_source（状态/日期/缓存抓取日/回退/原因）；净值、ETF 收盘、指数独立获取，单项失败不丢档案；指数失败时折溢价仍可计算。
  - 日报按持仓实际绑定指数逐个 pe_assess（不再只三大指数），与桌面同一评估日；新增 ETF 档案表与逐数据源日期表。
- **正负对照**：nav_response_validates_identity_and_integrity、premium_rejects_future_stale_and_tiny_nav、tracking_weekly_sampling_stops_pseudo_daily_error、tracking_dividend_window_stops_annualized_error；既有等比例/正向/断档用例保留。
- **证据级别**：UNIT + UI_REAL（详情 ETF 核验块显示三项来源/日期/状态；未调用真实净值接口时以缓存/真实公开接口渲染）。

### B4（P1）偏好并发保存

- **原反例**：两个纪律项同时保存时各自读旧文件再写回，后写覆盖先写；前端晚到响应把新确认回填成旧状态。
- **代码位置**：src-tauri/src/core/app_prefs.rs、src/app.js（loadDiscipline/保存、loadClosePref/saveClosePref）。
- **修复**：PREFS_LOCK 覆盖 set_discipline_field_in/set_close_action_in 的读取—修改—写回；前端 disciplineSaveSeq/closePrefSeq 只允许最新响应回填，晚到响应不刷新页面。
- **正负对照**：concurrent_discipline_writes_share_read_modify_write_scope（30 轮屏障并发，两字段均留存）；concurrent_discipline_and_close_pref_share_the_same_scope（20 轮，纪律+关闭偏好均留存）；既有失败保留旧状态用例保留。
- **证据级别**：UNIT（真实文件/线程）。

### B2（P2）强刷隔离与来源贯穿

- **原反例**：进程级 FORCE_REFRESH 使重叠的普通请求也绕过当日缓存；快照只记录一个 stale 布尔与来源串，无法区分数据日期/缓存抓取日/回退。
- **代码位置**：src-tauri/src/core/data.rs、src/app.js（dataSourcesHtml）、src-tauri/src/core/report.rs。
- **修复**：cached_json_with(key, bypass, fetch) 把策略随请求传递；sina_kline_with/sina_quotes_with/csindex_*_with/bond10_series_with/margin_info_with 逐层传递；fetch_market(force) 不再设置全局状态。MarketSnapshot.sources 记录每个数据源的 data_date/cache_date/stale/source；页面与日报逐项展示，缓存抓取日不冒充数据日期。
- **正负对照**：request_scoped_bypass_is_isolated_across_overlapping_requests（强刷 A、普通请求、强刷 B 屏障重叠；普通请求命中缓存且 fetch 计数 0；B 先结束不改变 A）；强刷失败保留当日好缓存用例保留。
- **证据级别**：UNIT + UI_REAL（总览/研判来源明细；日报渲染路径）。

### A2 / B1（P2）导入错误恢复与输入语义

- **原反例**：保存挂起时可重选文件/改预览/关闭；解析晚到在保存期间换文件；保存失败因 btnHtml 未定义而不解除禁用；首次买入日期，2026-01-20 被当快照日期；纯空格成本被当成 0；零/负成本在表单/列表/详情显示为“—”；18 1000 被猜成 18 份/1000 成本；OCR 510300→510388 未要求人工核对。
- **代码位置**：src/app.js（mergePreview、pickAndParseHoldingsFile、runOcr、openImportSheet、成本显示）、src/holdings-model.js、src-tauri/src/core/holdings_import.rs、src-tauri/src/core/ocr.rs。
- **修复**：
  - 冻结预览/来源/日期；importCommitPending 期间阻止重开、重选、改预览、清空、关闭；解析/OCR 晚到丢弃；btnHtml 定义；失败解除禁用并保留输入/错误/重试。
  - content_date 只认「数据日期/截至/快照日期/持仓日期」标签；支持 数据日期：20261118导出，拒绝首次买入日期；ISO 尾注可读但 Tgarbage 拒绝；文件修改时间独立展示。
  - normalizeRow 把纯空格归 NaN；零/负成本在表单、列表、详情忠实显示；收益率不适用单独说明。
  - OCR：多个 ≥10 整数时份额/成本均待确认；requires_manual_review=true；UI 明确提示基线错码 510300→510388，必须逐行核对。
- **正负对照（Node/Rust）**：A2 replay: A save pending, B confirmed, preview changed to C — disk is A+B with B source；B1 whitespace-only cost/shares are missing, not zero；B1 zero and finite negative cost are faithfully preserved；B1 ambiguous OCR row cannot overwrite an existing holding；ocr_row_ambiguous_numbers_require_confirmation；content_date_recovers_date_with_trailing_text；OCR 真实推理输出 510388，测试记录 OCR_ACCURACY=WRONG_CODE 并断言人工核对。
- **证据级别**：UNIT + UI_REAL（导入弹层渲染；未真实保存到用户数据）。

### UX（P2）持仓首屏及详情跨断点

- **原反例**：组合审阅整卡占据首屏、表格下移；操作主次不分；总览组合卡占半屏；980 打开详情后拉到 1920 仍停留模态，上下文不连续；Esc 关闭后焦点落到 body。
- **代码位置**：src/app.js、src/layout.css、DESIGN.md、UX-CONTRACT.md。
- **修复**：
  - 持仓顺序：标题/操作 → 摘要/状态 → 一行可展开组合审阅 → 搜索/表格；添加持仓 primary、导入 ghost、AI quiet；总览组合摘要横向三列，关注持仓/市场快照在其下。
  - resize 跨 1280 断点：窄窗模态 ↔ 宽窗侧栏保持 detailCode；关闭详情模态/按 Esc 焦点归还触发行；图表实例按 owner 清理/重建。
- **UI_REAL 记录**（最终 exe，独立 APPDATA/LOCALAPPDATA/WebView2 目录，合成 5 条持仓）：
  - 1280×820 CSS px（DPR 1，comfortable，dark）：5 行表格 bottom=562/626/690/754/819，均在 820 视口内；截图 evidence/ui-real-01-holdings-1280x820-dark.png。
  - 980×820 CSS px（dark）：详情模态标题“沪深300ETF”，截图 evidence/ui-real-02-holdings-detail-980x820-dark.png。
  - 1920×1221 CSS px（dark）：详情侧栏 510300 · 技术语气 偏弱，ETF 核验块可见，截图 evidence/ui-real-03-holdings-detail-1920x1221-dark.png。
  - 跨断点实测：980（sheet=true,panel=false,code=沪深300ETF）→ 1920（sheet=false,panel=true,code=510300）→ 980（sheet=true,code=沪深300ETF）；Esc 后 sheet=false，activeElement 为 DIV[data-hold-code=510300]。
  - 1280×820 light 总览：截图 evidence/ui-real-04-overview-1280x820-light.png；导入弹层：evidence/ui-real-05-import-1280x820-light.png。
- **NOT_RUN**：125%/150% 显示缩放（本机 100%，未改系统缩放）；纯键盘完整 Tab 流程未逐项截图。

### 文档

- docs/rules/market-review-rules.md：MR-ETF-02/03 改为算术差、同日合格交易日、过期/未来/净值滞后/极小净值状态、误差四项守卫与原因码；MR-ETF-01 登记 10 条与 2026-11-18 复核渠道。
- README.md：持仓曲线统一称“收盘价”，净值仅指基金单位净值；OCR 错码人工核对；AI 外发范围限定当前有效版本、无成本/份额；新增数据来源与时效表、缺口说明。
- installer/payload/README.txt、DESIGN.md、UX-CONTRACT.md、CHANGELOG.md 同步；仅描述已实现、可复验行为。

---

## 三、验证汇总

| 项目 | 结果 |
| --- | --- |
| 版本一致性 check_versions.ps1 | 1.2.19 / 1.2.19.0 通过 |
| cargo clippy --offline --all-targets -- -D warnings | 通过 |
| Rust 测试 | **175 passed, 0 failed, 1 ignored** |
| Node 测试 | **55 passed, 0 failed**（holdings 34 / research 13 / view-guard 8） |
| 安装器自检 | C2_SELFTEST_OK、C2_MANIFEST_SELFTEST_OK、RELEASE_CHAIN_SELFTEST_OK、PATH_GUARD_OK |
| 最终构建 | RELEASE_OK；BUILD_SOURCE_COMMIT=4de80cb；SOURCE_CLEAN=True |
| 归档核验 | ARCHIVE_CHECK=OK；601 个许可证文件；ECharts 5.5.1 / zrender 5.6.0 |
| 发布正向 | published v1.2.19；签名/内嵌 EXE/SHA256 校验通过 |
| 发布反例 | 错误提交、篡改清单、同版本不同哈希均拒绝 |
| 失败注入 | prereq/cargo/nsis/tag/manifest/switch 全部 exit=1 且旧配对 preserved=True |

### 最终产物

- 安装包：target/release dist 1219-final2/Shisui-Setup-1.2.19.exe
- 字节数：**24,415,727**
- SHA256：**888221d2f8b8b6018245aab02a6803e5c4cb007cceda9f3341ee9e1ecede6bcc**
- 内嵌主程序 SHA256：e904e3104c13e21d2cfc79182bb0eeb351244a6371d40fe195c2fabc2f7f2da7
- 构建清单：build-manifest-1.2.19.json（同目录，哈希与字节数一致）

---

## 四、NOT_RUN / 未解决（如实列出）

| 项 | 原因 | 复验方法 |
| --- | --- | --- |
| INSTALL_REAL：新装/原位升级/自选含空格目录/迁移到新目录/静默升级/卸载 | 本机无 Windows Sandbox/隔离 VM（WindowsSandbox.exe 不存在，启用可选功能需管理员）；禁止在宿主真实安装 | 在隔离 Windows Sandbox/VM 中执行安装矩阵，记录文件/快捷方式/任务/注册项前后状态与卸载后外来文件保留 |
| 真实计划任务迁移前后导出 | 同上；迁移逻辑仅合成 XML 自检 | 在隔离 VM 创建任务、导出 XML，升级后再次导出对比触发器/Enabled/Arguments |
| 125% / 150% 显示缩放 | 本机系统 100%，未改系统缩放；WebView2 内 CSS px 已实测 980/1280/1920 | 在 125%/150% 缩放的隔离桌面重复截图并记录 innerWidth/innerHeight/DPR |
| 生产签名/正式更新目录发布 | 仅允许离线测试密钥与隔离 updates 目录 | 由发布流程在受控环境用生产密钥执行；本轮只验证拒绝/正向路径 |
| 真实 AI 调用 | 避免外发；只验证生产请求构造与版本守卫 | 用用户自备测试 Key 在隔离环境调用一次，核对请求体无旧名称/旧观察 |
| 事件类证据、底层质量评分、样本外回放 | 任务明确留后续范围 | 不在本轮 |

## 五、结论

- C1/C2/C3、A2/A3/A5、B1/B2/B3/B4、UX、文档均已按反例实现修复，并有 STATIC/UNIT/UI_REAL/构建与隔离发布证据；
- 真实安装矩阵与 125%/150% 缩放未执行，整体状态为 **IMPLEMENTED_WITH_VALIDATION_GAPS**；
- 未推送、未发布、未写正式更新目录；停在本地候选，等待独立复验。
