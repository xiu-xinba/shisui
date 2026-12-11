# 拾穗（Shisui）全面审查问题修复与前端深度美化设计规范

- **日期**：2026-12-11
- **基线**：`2fd739c`（`1.4.0` + `version.4th = 10` = `1.4.0.10`）
- **方案选择**：方案 A（保留「宋刻书卷 × 朱砂账簿」美学体系，实施全链路问题修复与深度视觉精修）
- **范围**：`src-tauri/**`、`src/**`、`tests/**`、`installer/**`、`scripts/**`、`.github/workflows/ci.yml` 及根目录设计/验收/说明文档

---

## 1. 目标、非目标与全局约束

### 1.1 目标
1. 逐一消除 2026-12-11 只读全面审查发现的全部 Critical / Important 及高价值 Minor 缺陷（安全漏洞、数学/时区/空切片/并发竞态、无障碍与契约漂移、安装器版本号/引号隐患、测试覆盖与 CI 缺口）。
2. 在不破坏现有「拾穗」品牌识别与首屏密度预算的前提下，对前端 6 个主页面、工作面弹层、表格/账簿、AI 设置与 ECharts 图表完成系统性视觉与交互精修。

### 1.2 非目标
- **不改版本、不发布、不 push、不建 tag**：保持 `Cargo.toml` 为 `1.4.0`、`installer/version.4th` 为 `10`（`1.4.0.10`）。
- **不更换技术栈或重构为前端框架**：保留 Tauri 2 + Rust 2021 + 原生 HTML/CSS/JS + ECharts 5.5.1。
- **不新增投顾指令**：严格遵守 `PRODUCT.md`，不生成买卖指令、目标价、仓位比例或收益承诺；不外发 AI Key。
- **不改动仓库外/非代码目录**：不删除工作区 `.mimosa/`、`.worktrees/`、根目录 `原型/` 与 `research/`，不读写用户真实 `%APPDATA%\ashare-quant` 或 `E:\Shisui`。

### 1.3 全局约束
- 所有内容页保留 `总览 → 持仓 → 研判 → 罗盘 → 每日研判` 与独立 `设置` 顺序及中文术语。
- 保留红涨绿跌（`--up` / `--down`）、`tabular-nums` 等宽数字、桌面/serve/demo 三运行时隔离与 `UX-CONTRACT.md` 980×640 / 1280×820 首屏几何预算。
- 忙碌态提交按钮继续使用 `aria-disabled="true"` + `aria-busy="true"` + 事件守卫保留键盘焦点，不使用原生 `disabled`。

---

## 2. 架构与模块划分

按既定边界分 4 条并行清晰的工作线实施，各工作线保持可独立测试：

1. **后端安全、数学与可靠性（`src-tauri/**`）**
2. **前端安全、并发、状态与可测性（`src/*.js`、`src/index.html`）**
3. **视觉系统、无障碍与深度精修（`src/styles.css`、`src/layout.css`、`src/research.css`、`src/quota.css`、`src/app.js` 渲染标记与 ECharts 配置）**
4. **测试、安装器、CI 与文档同步（`tests/**`、`installer/**`、`scripts/**`、`.github/workflows/ci.yml`、根目录与 `docs/**`）**

---

## 3. 工作线一：后端安全、金融计算与可靠性设计

### 3.1 路径穿越与本地文件访问收口
1. **`save_financial_report`（`src-tauri/src/core/research_cmd.rs`）**
   - 写入前必须先调用 `R::normalize_financial(&mut report)`（强校验 6 位代码与 `YYYY-MM-DD` 期间），再校验 `validate_path_id` 构造的文件名 `{code}-{period}`。
   - 写入前后分别执行 `assert_candidate_path_inside(&dir, &path, "财报")` 与 `assert_written_path_inside(&dir, &path, "财报")`。
   - `save_research_bundle_in` 中写入 `.md` 伴生文件不再 `let _ = write_atomic(...)`，直接向上传播真实 I/O 错误。
2. **`run_ocr` 与 `parse_holdings_file`（`src-tauri/src/main.rs`、`src-tauri/src/core/holdings_import.rs`）**
   - 在后端维护进程级 `Mutex<HashSet<PathBuf>>`（`AUTHORIZED_PICKED_PATHS`），仅由 `pick_image` 与 `pick_holdings_file` 在用户通过原生文件对话框选中后登记规范化路径；`run_ocr` 与 `parse_holdings_file` 拒绝任何未登记路径及 UNC 网络路径（`\\server\share`）。
   - 消除 `metadata().len()` + `fs::read()` 的 TOCTOU：`holdings_import::parse_holdings_file` 与 `main.rs::read_ocr_preview` 改用 `File::open` + `.take((MAX_BYTES + 1) as u64)` 有界读取并校验未超限；UTF-8 BOM 分支改用严格 `std::str::from_utf8` 而非 `from_utf8_lossy`。
3. **Tauri 配置收口（`src-tauri/tauri.conf.json`）**
   - 确认前端 OCR 预览已全部走 `read_ocr_preview` IPC 后，关闭不再使用的 `assetProtocol`（移除 `asset:` / `http://asset.localhost` CSP 与预览目录 scope）。

### 3.2 AI 端点校验与 `--serve` 隔离边界
1. **`ai_endpoint::validate_base_url` 与 `ai_request`（`ai_endpoint.rs`、`main.rs`）**
   - 拒绝含 `userinfo@`、query（`?`）、fragment（`#`）、反斜杠（`\`）及 ASCII 控制字符的 `base_url`（同步更新单测预期）。
   - `ai_request` 响应体改用 `core::data::read_body_limited_str` 有界读取，与 `fetch_ai_models` 保持一致。
2. **`--serve` 非 Windows 门禁与宿主机凭据隔离（`serve.rs`、`commands.rs`）**
   - `peer_is_current_user` 在 `#[cfg(not(windows))]` 下默认 fail-closed（返回 `false`），仅当环境变量 `SHISUI_SERVE_ALLOW_UNVERIFIED_PEER=1` 显式开启时放行（本地开发调试用途）。
   - 当 `--serve` 使用隔离 `--data-dir`（`crate::core::store::data_dir_overridden() == true`）时，保留 `fetch_quotas()` 返回的 4 张 `QuotaCard` 结构：`opencode_card` 正常读取当前 `--data-dir` 下的 `ai_config.json`，而 `codex_card`、`copilot_card`、`claude_card` 在入口处短路返回 `status: "empty"`、`status_text: "隔离模式已跳过"`、`note: "使用 --data-dir 隔离运行时不读取宿主机本机凭据目录"`，不再读取宿主机 `~/.codex` / `~/.cc-switch` / `~/.claude`；同步在 `quota.rs` 对 Copilot GitHub 登录名做脱敏展示。

### 3.3 更新锁定与版本号解析一致性
- `update.rs` 临时安装脚本：打开 `$staging` 锁定文件时尝试移除 `FileShare::Delete`（仅 `FileShare::Read`），并校验 `valid_version` 与 `version_parts` 严格按 `u32` 解析（超界拒绝而非 `unwrap_or(0)`），与 PowerShell `[uint32]` 对齐。
- 启动 `/UPDATEVIEW` 时检查并传递无引号结尾 `/D=<current_exe_dir>`（作为 NSIS 最后一个参数）作为注册表 `InstallDir` 的兜底，避免注册表缺失导致安装到默认路径而自检失败。

### 3.4 金融计算、时区、线程健壮性与性能
1. **线程 `join` 错误隔离（`data.rs`、`quota.rs`）**：将所有 scoped worker `.join().unwrap()` 改为映射为 `Err(...)` 或错误 `QuotaCard`，杜绝单数据源线程 panic 拖垮全局刷新。
2. **统一 UTC+8 东八区日历（`trading_calendar.rs`、`raw_archive.rs`、`pack.rs`、`main.rs`）**：`today_report_decision()` 及行情/原始归档日期键统一使用 `data::now_cst()`（UTC+8），消除跨时区主机日历门禁错判。
3. **持仓与研报数值边界（`store.rs`、`portfolio.rs`、`report.rs`）**：
   - `save_holdings` / `save_holdings_checked` 校验每条持仓的 `shares.is_finite() && shares >= 0.0` 及 `cost.is_finite()`，拒绝 `NaN`/`Inf` 写入 JSON。
   - `portfolio.rs` 中 `by_index` 权重聚合过滤 `p.holding.shares > 0.0 && p.holding.shares.is_finite()`。
   - `report.rs` 与前端 `RM.portfolioStats`（`src/research-model.js`）、`src/app.js` 持仓列表/详情/总览账簿及 `tests/research-model.test.js` 统一支持有效摊薄负成本：`cost.is_finite() && cost != 0.0` 均计入有成本基数（`t.cost` / `t.pnl_cost` / `t.pnl_mv` / `pnl_count`）与绝对浮盈金额（`pnl = pnl_mv - pnl_cost`）；仅在成本 `> 0.0` 时计算收益率百分比 `pnl_pct`，成本 `<= 0.0` 时收益率显式展示 `—`，杜绝负分母符号反转或被误判为“缺失成本”。`cost == 0.0` 或非有限/空值仍计为缺失/不可用。
4. **`signals.rs` 边界防护**：
   - `rsi_last_impl` 首行检查 `if close.len() < 2 || n == 0 { return 50.0; }`。
   - `drawdown_depth` 检查 `hi.is_finite() && hi > 0.0`。
   - `technical_observations` 验证输入序列长度 `>= 70` 且全部元素 `is_finite() && > 0.0`。
5. **分位数口径与算力优化（`data.rs`、`valuation.rs`、`compass/analysis/real_data.rs`、`etf_metrics.rs`）**：
   - 将 `data::percentile_last` 统一为 `(below + 0.5 * equal) / n`（与 `valuation::percentile_rank`、`real_data::percentile_of` 完全一致，并核对/补全相关单测）。
   - `real_data::price_percentile` 与 `volume_percentile` 显式按日期去重排序；`build_inputs` 预排序去重一次并用 `partition_point` 切片，将复杂度从 $O(N^2 \log N)$ 降至 $O(N \log N)$。
   - `csindex_indicator_uncached` 检查 `f.is_finite()`；`etf_metrics.rs` 使用 `1e-9` 浮点容差与括号深度感知的 JSON 数组边界解析。
   - 收敛不必要的 `#[allow(dead_code)]`（测试专用辅助函数迁入 `#[cfg(test)]`），拆解过长逻辑中的纯辅助段落。

---

## 4. 工作线二：前端安全、并发、状态与契约补全

### 4.1 全量消除 `innerHTML` 漏转义与 Token 暴露
- 修复 [app.js](file:///d:/Desktop/code/just%20a%20demo/ashare-quant-tauri/src/app.js#L2600) `renderImportResult` 中 `metaText` 裸插值，统一包裹 `esc(...)`。
- 审计并转义所有 `innerHTML` 模板中的外部/后端/导入字段：`evidenceNoteText`、`temperatureSub`、`hs300Notes`、`amountNote`、`volumeNote`、`model.ruleVersion`、`peEvidenceRow`/`peEvidenceRowRs` 的 `p.sample`、`RM.spreadSentence`、`snapshot.coverage?.available`、`rv.unverified_count`、`t.window`、`st.report_count`；对 `esc()` 补充单引号 `'` -> `&#39;` 转义。
- `update-ui.js` 的 `escText` 提供内置 HTML 转义回退，并对 `progressHtml` 的 `percent` 做 `0..100` `Number.isFinite` 钳位。
- `bridge.js` 读取 `<meta name="shisui-serve-token">` 后立即从 DOM 移除该 `<meta>` 节点。

### 4.2 异步竞态与生命周期修复
1. **软件更新状态机（`src/update-ui.js`）**：引入独立单调递增 `updateInstallSeq`，在 `#update-cancel` 与 `startInstall` 时递增；`alive()`、`catch`、15 秒超时回调均校验 `seq === updateInstallSeq && token === updateSheetRun`；进入 `"done"` 时正确释放交互锁或保持明确状态。
2. **持仓加载与顶部刷新（`src/app.js`）**：
   - `loadHoldings` 仅在首次未加载或队列内实际执行读取时标记 `"loading"`，并发调用复用同一在途 Promise；先置 `state.holdingsLoadState = "ready"` 再触发 `computeSignals()`。
   - `refreshMarket()` 单独维护 `state.marketRefreshing` 标志，直到 `Promise.all([loadMarket(true), computeSignals(), refreshCompassFromTopBar()])` 的 `finally` 才恢复 `[data-retry-market]` 可用态。
3. **ECharts 生命周期与健壮性（`src/app.js`）**：
   - `requestAnimationFrame` 回调内初始化 `#idx-chart` 与 `#holding-chart` 前，先检查当前仍处于对应页面/模式/宽屏/非空序列，防止快速切页后在隐藏 DOM 中泄漏孤立实例。
   - 抽取共享图表构造辅助函数，安全处理缺失日期字符串与 `NaN`/`null` 收盘价；`resize` 监听通过 `requestAnimationFrame` 合并节流。
4. **其他前端逻辑缺陷**：
   - `#rw-import-file` `change` 结束时重置 `input.value = ""`。
   - 非按钮 `[data-nav]` 键盘激活补传 `researchMode`。
   - `web-adapter.js` 的 `isPrivateHost` 正确解码浏览器 `URL` 规范化的 `[::ffff:7f00:1]` 十六进制 IPv4-mapped 地址；版本号统一为 `"1.4.0-web"`；`get_etf_metrics` / `save_holdings_checked` 同时兼容 snake_case 与 camelCase 参数；`fileTokens` 在替换或清理时释放旧引用。

### 4.3 无障碍与 `UX-CONTRACT.md` 补齐
1. **忙碌态按钮统一**：将 `wireResearchWorkbench`、`[data-retry-market]`、`bindAiEditor`、`renderDataPanel`、`wireHoldingsConflictReload` 从 `disabled = true` 统一改为 `aria-disabled="true"` + `aria-busy="true"` + 事件守卫。
2. **罗盘第 3 折叠区与失败 chip**：在 `renderCompass()` 补齐第 3 个 `<details class="cp-secondary">`「技术指令说明」（展示只读 CLI 校验命令说明与 `conclusion_allowed=false` 口径边界，与 `UX-CONTRACT.md:95` 一致），并在 `syncCompassSecondarySummary()` 中优先判定 `state.compass.walkforwardError` 显示 `"读取失败"`。
3. **模型选择器 ARIA 与 Esc 优先级**：
   - 移除 `#ai-model` 上的重复 `role="combobox"` / `aria-expanded` / `aria-controls` / `aria-haspopup`，保持其为纯文本框以便手输自定义模型 ID；`#ai-model-caret` 补初始 `aria-expanded="false"`、`aria-controls="ai-model-pop"` 与 `aria-haspopup="dialog"` 并随 `openPop`/`closePop` 同步。
   - 将 `#ai-model-search` 设为唯一聚焦组合框：`role="combobox" aria-expanded="true" aria-controls="ai-model-list" aria-autocomplete="list"`（配合 `aria-activedescendant` 指向高亮选项）；当 `focusout` 移出 `#ai-model-field` 时自动关闭 `#ai-model-pop`。
   - 全局捕获阶段 `Escape` 优先级扩展为：**弹层 > 打开的下拉框（`#ai-model-pop`） > 详情面板 > 全屏**。
4. **收敛 `aria-live="polite"` 范围**：从 `#compass-assessment`、`#report-status`、`#data-status`、`#pack-status-body`、`#pack-health-body` 移除容器级 `aria-live`/`aria-atomic`，仅保留在专用简短状态节点上。
5. **删除确认文案**：`confirm` 明确给出标的名称、代码与仅删本地列表不删行情缓存的影响范围；清理全部死函数与被 `update-ui.js` 覆盖的重复函数。

---

## 5. 工作线三：前端深度美化设计（「宋刻书卷 × 朱砂账簿」精修）

> 遵循 `impeccable` 的 Operate 模式原则与 `craft-floor.md`：精修保持原视觉世界，以精密、克制、可读性与纸墨质感为最高准则，零装饰性炫技。

### 5.1 必须修复的视觉与布局缺陷
1. **模型下拉框裁剪**：移除 `.settings-card-ai` 的 `overflow: hidden`（改为在内部侧栏/主区按需设边线），确保 `#ai-model-pop` 完整浮出卡片。
2. **粘性底栏 22px 漏底**：为 `.sheet > .sheet-actions, .sheet .sheet-actions` 与 `.import-confirm` 补齐底部贴边遮罩（如 `padding-bottom: 22px; margin-bottom: -22px;`），消除正文穿透透字。
3. **暗色对比度修复**：将 `.settings-panel [data-close-pref].active`、`.theme-option-state`、`.update-version-row .to`、`.action-card li::marker` 从 `--primary` 换为 `--accent-ink`（`#ef927d`，暗色对比度 `>7.5:1`）。
4. **类名冲突与漏样式**：重命名 `ol.update-flow` 为 `ol.update-steps-bar`；为 `.quota-not-queried`（跨全宽 `1 / -1`）与 `.ai-review-model` 补齐正式样式；为 `.btn[aria-disabled="true"]` 屏蔽 `:hover` 高亮。
5. **断点与响应式补全**：
   - `research.css` 将 `@media (max-width: 1279px)` 改为 `max-width: 1279.98px`，消除 Windows 125%/150% 缩放下的断点空窗。
   - `≤680px` 下 `.import-sheet .row-grid` 增加横向滚动或紧凑换行适配；`.ov-pe-row` / `.rs-pe-row` 适配窄屏列宽；3 格 `.overview-ledger` 在 2 列网格时最后一项 `grid-column: 1 / -1` 通栏呈现；`quota.css` 断点与 `980px` 对齐；`.sheet` 最大高度统一 `100dvh`。
6. **`prefers-reduced-motion` 修复**：不再用全局 `*, *::before, *::after { animation-duration: .01ms !important }` 杀死 `.spinner`，而是精准对显式动画/过渡降噪，并尊重 `[data-motion="full"]` 用户显式选择。

### 5.2 深度视觉精修方向（5 个抓手）
1. **纸墨层级与细线体系重整**
   - 统一全站圆角收拢至 `--radius-control`（2px）/ `--radius-panel`（2px），消除 `.cell`（10px）、`.mini-seg`（8px/6px）、`.apc-badge`（999px）的圆角割裂感。
   - 强化四层纸墨表面对比（左轨 `--sidebar-bg` → 画布 `--bg` → 账簿卡 `--surface` → 悬浮交互态 `--surface-2`），用细微顶部内高光/压边细线与更克制的虚线辅助分隔，赋予卡片与表格“雕版线装账册”的精致质感而不增加重阴影。
   - 优化 `#workspace-top`、`.context-bar`、`#workspace-foot` 的字重与间距节奏，明确视觉主次。
2. **核心数字、宋体题名与账簿排版精雕**
   - 保持 `980×640` 预算内各元素高度不膨胀的前提下，精细化 `.ledger-value`、`.hold-num`、`.ov-kv` 与 `.unit`（亿/万亿/%）的大小与透明度落差，让数字一眼可读、单位不抢主值。
   - 统一持仓页与总览页空态（空持仓、搜索无结果、待导入）及罗盘未选中/缺失块的引导排版，使空态呈现清楚的动作提示与安静的版面平衡。
3. **全站交互态与微反馈统一**
   - 统一所有可点击数据行（`.ov-focus`、`.hold-row`、`.cp-row`、`.ai-provider-card`、`.ai-preset-card`）的朱砂左标线、浅底高亮、hover 标题变色与键盘 `:focus-visible` 2px 朱砂环。
   - 优化原生 `<details>` 折叠条（`.cp-secondary`、`.overview-sources`、`.research-summary-details`）的展开指示符与内边距过渡；为表格排序表头与按钮补充更清晰的按压/选中态反馈。
4. **ECharts 图表宋刻纸面化精修**
   - 提炼统一图表主题构建器：将坐标轴刻度线、虚线网格、十字准星、`markLine`/`markPoint` 与浮动 Tooltip 样式（`--surface` 背景、`--hairline` 边框、`--serif` 标题与 `tabular-nums` 对齐数值）纳入统一视觉语言；优化面积填充渐变与零线参考线，消除默认 ECharts 的生硬感。
5. **CSS 架构与文档清理**
   - 删除 `styles.css` 与 `layout.css` 中的死选择器（`.date-chip`、`.cp-grid`/`.cp-card`）与被覆盖的重复断点块；将 `#tab-research` 规则迁回 `research.css`，字面色 `#fff` / `rgba(127,127,127,.18)` 替换为语义令牌。
   - 同步修正 `DESIGN.md`、`.impeccable/design-full.md`、`.impeccable/surfaces/overview.md` 中的精确色值、字号与布局说明，使设计文档与代码 100% 一致。

---

## 6. 工作线四：测试、安装器、CI 与文档同步

1. **前端自动化测试扩展（`tests/**`）**
   - 在 `tests/web-adapter-sandbox.js` 每次调用重置模块缓存（隔离 `fileTokens` 等模块闭包状态）。
   - 新增 `tests/bridge.test.js` 与 `tests/update-ui.test.js`：通过注入轻量 DOM/fetch 桩，真测 `bridge.js` 的 token 注入/清除、HTTP 错误码映射与 `LOCAL_SERVE_COMMANDS` 拦截，以及 `update-ui.js` 的 4 步流转、取消竞态、A/B 清单变更重确认。
   - 抽取并测试 `app.js` 关键纯编排逻辑（转义、上下文条/状态派生、ECharts 数据清洗）。
2. **NSIS 安装器与发布脚本加固（`installer/**`）**
   - `build_release.ps1` 额外传入 `/DPRODUCT_VERSION_FULL=$versionFull`，`setup.nsi` 在欢迎页文案、`BrandingText`、`.shisui-owned`、`write_pending.ps1`、`check_install_conflict.ps1`、`retire_old_uninstaller.ps1` 中统一使用 4 段版本，避免同 3 段号跨目录升级卸载件重名冲突；`check_versions.ps1` 同步校验 `PRODUCT_VERSION4`。
   - `setup.nsi` 调用 PowerShell 前剥离 `$INSTDIR` / `$PreviousShisuiDir` 尾随反斜杠，彻底消除 `\"` 引号转义风险。
   - 删除 `retire_old_uninstaller.ps1` 重复的 `if ($Undo)` 死代码块；修复 `build_release.ps1` 硬编码 `.shisui-files` 末行断言，补齐 `ONNX-Runtime-ThirdPartyNotices.txt`/`MPL-2.0.txt`/`Zlib.txt` 校验并检查 `icacls` 退出码。
   - 用仓库内合成夹具替换 `conflict_selftest.ps1` 与 `retire_old_selftest.ps1` 中的开发者本机绝对路径。
3. **脚本、CI 与说明文档同步**
   - `scripts/test.ps1` 对 `cargo clippy`/`cargo test` 增加 `--locked`，支持可选 `-Smoke` 运行 `smoke_release.ps1`；扩展 `scripts/smoke_release.ps1` 验证 `--serve` 401/403/CSP/目录锁与持仓 CAS 接口；评估在 `.github/workflows/ci.yml` 增加许可证/资源清单静态自检。
   - 修正 `installer/payload/README.txt`（更新 `F11` 快捷键、补全 5 个导航项、删除重复段落）、更新 `README.md` 测试清单、调和 `docs/PLAN.md` 矛盾描述并整理计划勾选状态。

---

## 7. 验收与验证标准

- **Rust**：`cargo clippy --manifest-path src-tauri/Cargo.toml --locked --all-targets -- -D warnings` 与 `cargo test --manifest-path src-tauri/Cargo.toml --locked` 全量通过（含新增路径穿越、负成本、空切片、UTC+8 时区、URL 校验测试）。
- **JS/前端**：所有 `src/*.js` 通过 `node --check`，`tests/*.test.js` 全套通过（含新增 `bridge`/`update-ui`/图表清洗测试）。
- **安装器与烟测**：`check_versions.ps1`、7 个 `installer/*_selftest.ps1`、`Test-ReleasePathGuard` 与扩展后的 `smoke_release.ps1` 通过。
- **界面与契约复检**：在本地静态预览及真实渲染视口（`980×640`、`1280×820`、`1440×900` 及窄屏 `≤680px`、深/浅双主题）核查首屏预算、模型下拉、粘性底栏、对比度与键盘焦点，并更新验收记录。
