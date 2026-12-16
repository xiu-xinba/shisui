# T3 渲染边界硬规则与 CONTRACT-03 验收记录

- 日期：2026-12-16
- 基线：`ed6c99e`（1.5.1 发布后文档记录，工作树干净）
- 范围：`docs/PLAN.md` §12 T3；无前端框架/构建链、无版本号变更、未 push/publish/tag。
- 关联硬规则：[docs/rules/render-boundary.md](../../../../rules/render-boundary.md)
- 浏览器证据：[browser-evidence.json](browser-evidence.json)

## 1. 结论

T3 与 CONTRACT-03 已完成并通过本地门禁、真实 Node 套件与 headless Edge 交互复核：

- `computeSignals()` 只在请求仍是最新且版本被 `signalGate.accept` 接受时结束 loading 并刷新只读槽位；陈旧/不被接受的请求不写业务状态、不触发任何当前页重绘。
- 持仓编辑抽屉、AI 设置表单、纪律确认表单三处已按 `data-render-readonly`（只读）与 `data-render-form`（表单）物理分离并通过真实浏览器验证：草稿、焦点、选区、滚动与（工作台）IME 组合态保持；AI 放弃确认取消保持原稿，确认后真正回滚到已保存值。
- 门禁：`scripts/test.ps1 -Smoke` → `TEST_OK`、`SMOKE_OK`、`VERSION_INFO_OK 1.5.1`；Rust 518 + 6 = **524 passed / 1 ignored**；Node **10 套件 / 194 项全过**（较基线 183 增加 11 项）；7 个安装器自检、隐藏 PowerShell 静态守卫通过。
- 浏览器：Microsoft Edge `159.0.4402.55`（headless/CDP，`file://` demo，viewport 1280×720；持仓滚动验收临时缩至 1280×500 后恢复）**14/14 checks PASS**，5 张截图存档。
- 用户复核（2026-12-16）：已查看本验收报告与 5 张截图，确认三处表单的草稿、焦点与选区保持符合预期。

## 2. 改动与提交（均为独立提交）

| 提交 | 内容 |
| --- | --- |
| `0f55655` | `docs(rules): define render boundary and form preservation contract`：新增 `docs/rules/render-boundary.md`，PLAN §12 T3 链接。 |
| `fcf895e` | `feat(view-guard): add readonly and editor redraw predicates`：`canRedrawReadOnly`/`canRedrawEditor` 纯谓词与 2 项单测。 |
| `9da81d9` | `fix(render): protect holdings forms and stop stale signal redraws`：CONTRACT-03 修复；`writeReadOnlyHtml`；持仓只读槽位/信号派生提取/活跃搜索实时取数；持仓刷新不再整页重绘或触碰编辑弹层；陈旧信号动态测试。 |
| `46a3d5d` | `feat(research): protect discipline form and workbench from background redraw`：纪律只读证据/表单拆分；研报工作台 `data-render-form`；`refreshResearchReadOnly`；纪律保存 `aria-disabled` 忙态与保存后同键焦点归还；loader 改走只读刷新。 |
| `16057f6` | `fix(ai): keep active provider editor intact during readonly refresh`：AI 只读清单/额度网格与编辑器拆分；`applyAiProvidersState(opts)` 守卫 + 只读刷新函数；确认放弃真正回滚 DOM；AI 动态测试。 |
| `a6aade9` | `refactor(research): atomically redraw only readonly research slots`：行情研判非 checklist 页签也只更新只读摘要/证据槽位并重绑只读控件，不重建页签骨架。 |
| 本次文档提交 | 更新 PLAN/CHANGELOG/README、验收记录与浏览器证据；CI/smoke 纳入 `render-boundary.test.js`；未改版本号、未 push。 |

## 3. 硬规则与实现映射

- **硬规则文件**：`docs/rules/render-boundary.md` 定义了只读/表单 DOM 标记、统一写入口、后台刷新范围、陈旧结果、离开/主题/分区切换存弃约定和评审清单。
- **纯谓词（`src/view-guard.js`）**：
  - `canRedrawReadOnly({markedReadOnly, markedForm, containsForm, containsEditable, activeInside})`：仅当目标标记只读、不是表单、不含表单/可编辑控件且焦点不在内部时为 `true`。
  - `canRedrawEditor({force, dirty, activeInside})`：仅显式 `force` 或（无草稿且焦点不在编辑区）时允许 `innerHTML` 重绘编辑区。
- **DOM 写入手（`src/app.js`）**：`writeReadOnlyHtml(el, html)` 在真实 DOM 上把上述事实传入 `VM.canRedrawReadOnly`，拒绝时返回 `false` 且不修改 DOM；允许时保留容器自身 `scrollTop/scrollLeft`。Node 极简假 DOM 无 `hasAttribute` 时按测试桩写入（真实浏览器仍走守卫）。
- **CONTRACT-03**：`computeSignals` 的 `finally` 改为：
  ```js
  if (signalGate.accept(req, state.holdingsRev)) {
    state.signalsLoading = false;
    refreshSignalReadOnlyViews();
  }
  ```
  `refreshSignalReadOnlyViews()` 只分派持仓（`refreshHoldingsReadOnly()`）或总览（`renderOverview()`），不再包含 research/report/settings 页整页重绘。`loadMarket` 初始加载骨架不再重绘 reports 工作台；`loadMarket`/`loadHoldings` 完成时分别调用 `refreshResearchReadOnly()`/`refreshHoldingsReadOnly({review:true})`，不再无条件 `renderResearch()`/`renderReportPage()`。

## 4. 三处表单落实细节

### 4.1 持仓编辑抽屉与持仓页

- 编辑/详情抽屉位于 `#overlay > #sheet`，与 `#tab-holdings` 页面容器分离；`overlay.open` 时 `#app` 设 `inert`。
- `renderHoldings` 将只读区拆成槽位并标记：`#holdings-status-slot`、`#holdings-summary-slot`、`#hold-rows`、`#hold-notes-slot`、`#pf-review-body`（均 `data-render-readonly`）；搜索工具栏 `.hold-toolbar`（含 `#holdings-search` 与清除按钮）为 `data-render-form`。
- `refreshHoldingsReadOnly(opts)` 仅在这些槽位写入：状态、摘要、行（`renderHoldingsRows` 经 `writeReadOnlyHtml`）、提示、组合审阅；详情面板若焦点不在其内才同步，详情模态单独 `syncOpenDetailSheet()`，编辑弹层 (`state.sheetKind === "edit"`) 完全不被触碰。缺骨架/加载错误的过渡才允许 `renderHoldings()` 整页渲染（此时没有可编辑控件）。
- 搜索框 `input`、清除按钮、排序后的 `renderHoldingsRows` 不再捕获旧 `sigByCode`，改为每次从当前 `state` 取有效信号；清空搜索只更新只读行并归还搜索框焦点。
- 浏览器证据：编辑表单输入 `草稿持仓-保留`、成本值 `3.99678`、选区 `[4,4]`、滚动 `30px`（500 高视口，`maxScroll=118`）后执行 `computeSignals()`、`loadMarket(true)`、`computeSignals()`、`refreshHoldingsReadOnly({review:true})`；`#sheet.innerHTML` 与输入节点身份不变、焦点仍在 `#hf-cost`、选区/值/滚动保持，且只读摘要槽位已刷新（通过预先替换 sentinel 验证）。关闭确认取消：`closed=false`、弹层/DOM/草稿/焦点保持；确认接受：关闭并复原状态。截图 `01-holdings-edit-draft-after-background.png`。

### 4.2 AI 设置表单

- `renderAiPackagePanel` 中 `#ai-provider-list`（及 `#quota-grid`）标记 `data-render-readonly`，`#ai-provider-editor` 标记 `data-render-form`。
- `refreshAiSettingsReadOnly()` 只读刷新：仅对 `#ai-provider-list` 用 `writeReadOnlyHtml` 重绘清单，更新 `#ai-provider-count` 与额度按钮状态，不引用编辑器、不调用 `bindAiEditor`。`loadMarket` 后台完成若落在设置→模型设置，也只调用此函数。
- `applyAiProvidersState(opts = {})`：先更新清单/计数/额度按钮（显式动作重绘清单时记录并还原同一 `data-provider-id` 焦点的档案卡），再用 `VM.canRedrawEditor({ force: !!opts.forceEditor, dirty: !!state.aiDirty, activeInside })` 决定是否重建编辑器；所有显式状态变化调用点（`confirmLeaveAiDirty`、`reloadAiProviders`、`selectAiProvider`、`startNewAiDraft`、保存成功、设为当前、复制、删除、初始面板装载）传 `{ forceEditor: true }`；后台/非强制调用在 `aiDirty` 或焦点在编辑器中时保持原表单 DOM。
- 输入监听持续把 name/url/model/key 同步到 `state.aiDraft`；`confirmLeaveAiDirty()` 取消时返回 `false`，不调用 discard/apply；确认时 `discardAiDraft()` 重置草稿（Key 输入清空），再 `applyAiProvidersState({forceEditor:true})` 强制回显已保存值。
- 浏览器证据：新增草稿名称 `草稿档案-勿覆盖`、URL `https://api.deepseek.com/v1`、URL 选区 `[8,16]`、面板滚动 `40px`（`maxScroll=230`，`aiDirty=true`）后执行 `loadMarket(true)`、`applyAiProvidersState()`、`refreshAiSettingsReadOnly()`；输入节点身份/HTML/值/焦点/选区/滚动与草稿状态全部保持。原生 JS `confirm` 取消放弃：返回 `false`、草稿/DOM 保持；确认放弃：返回 `true`、`aiDirty=false`、草稿及编辑器回显 `OpenCode Go（演示）` + `https://opencode.ai/zen/go/v1`，旧草稿名不再残留。截图 `02-ai-draft-after-background.png`、`03-ai-confirmed-discard-rollback.png`。

### 4.3 纪律勾选（研判 → 观察清单）

- 说明：当前代码中资金纪律确认在 `研判` 页 `观察清单` 页签的 `#discipline-card`（README/report 如实描述；不改菜单或存储）。
- `rsChecklist` 拆成 `#discipline-evidence`（`data-render-readonly`：市场观察、PE 证据重复列示、纪律清单只读文本）与 `#discipline-card`（`data-render-form`：确认按钮与 `#discipline-body`）。
- `refreshResearchReadOnly` 在 checklist 页签仅写 `#research-summary-slot` 与 `#discipline-evidence`（并重绑 `#rs-ai`），绝不调用 `loadDiscipline()` 或触碰 `#discipline-card`/`#discipline-body`；reports 模式直接返回 `false`，行情研判页其他页签只更新只读摘要与 `#research-section-readonly`（并重绑情绪页控件），不重建页签和页面骨架。
- 保存按钮用 `aria-disabled`/`aria-busy` + `disciplineBusy` 事件守卫，不再设置原生 `disabled` 而导致焦点掉到 body；保存进行中后台刷新只改只读证据；成功后 `loadDiscipline({focusKey})` 从磁盘重读并把焦点还给同一 `data-disc` 键的新按钮。
- 浏览器证据：用包装后的 demo bridge 对 `save_discipline` 人为增加 260ms 延迟；点击 `surplus_confirmed`“确认”后确认 busy 状态 `aria-busy/aria-disabled=true`、原生 `disabled=false`、焦点在原按钮；期间执行 `computeSignals()`、`loadMarket(true)`、`refreshResearchReadOnly()`（并用 sentinel 证明只读证据刷新），表单 `#discipline-body.innerHTML` 与按钮身份保持不变、焦点仍在原按钮；保存完成后 `get_discipline.surplus_confirmed=true`、新按钮标签“撤销”、焦点落在同一 `surplus_confirmed` 新按钮且无残留 busy 属性。截图 `04-discipline-save-after-background.png`。

### 4.4 研报工作台（`#rw-fin-text` 焦点/IME）

- `researchWorkbenchHtml` 根节点 `#research-workbench` 标记 `data-render-form`；`refreshResearchReadOnly` 在 `state.researchMode === "reports"` 时立即返回 `false`，`computeSignals` 完成/陈旧结果均不再调用 `renderResearch`；`loadMarket` 初始/最终均不重绘工作台。
- 浏览器证据：切到研报工作台 → 个股范围 → 在 `#rw-fin-text` 输入草稿后用 CDP `Input.imeSetComposition` 注入组合态 `caiwu`（`compositionstart=1`、`compositionupdate=1`、`ended=0`，选区 `[9,9]`，焦点在 textarea）；执行 `computeSignals()`、`loadMarket(true)`、`computeSignals()` 后仍为同一 textarea、同一 DOM HTML、焦点/值/选区/滚动保持、组合态仍未结束（`ended=0`）。截图 `05-research-workbench-ime-after-background.png` 中 `caiwu` 带输入法组合下划线/高亮。

## 5. 自动化验证记录

### 5.1 Node 与 smoke 门禁

- `node --check src/app.js`、`node --check src/view-guard.js`：通过。
- `node --test tests/*.test.js`：**194 passed / 0 failed**（10 个套件；183 基线 + 11 新增：`render-boundary.test.js` 8 项 + `view-guard.test.js` 3 项动态回归）。
- 新增套件 `tests/render-boundary.test.js` 覆盖：纯谓词边界 2 项；CONTRACT-03 源码不变量 2 项；持仓只读写入保护 1 项；纪律/研报表单拆分 2 项；AI 编辑区保护 1 项。
- 新增 `tests/view-guard.test.js` 动态回归 3 项：陈旧/不被接受的 `computeSignals` 结果不覆盖新信号且不触发只读刷新；AI 脏编辑器在只读刷新/非强制 `applyAiProvidersState` 下 DOM 保持、确认取消保持、确认放弃回滚；持仓只读刷新保留搜索表单、纪律只读刷新保留 `#discipline-body`、reports 工作台跳过刷新。
- `scripts/test.ps1 -Smoke`（终次）：`TEST_OK`、`SMOKE_OK`、`VERSION_INFO_OK 1.5.1`、`NO_HIDDEN_POWERSHELL_OK`、7 个安装器自检全 OK；Rust `518 passed / 1 ignored` + helper `6 passed` = **524 passed / 1 ignored**；Node 10 个套件合计 46+40+30+8+13+19+9+8+5+16 = **194 passed**。
- `scripts/test.ps1` 的 `$nodeTestFiles` 与 `.github/workflows/ci.yml` 已加入 `tests/render-boundary.test.js`；`test.ps1` 保持 UTF-8 BOM（首 3 字节 `239,187,191`），PowerShell 解析 0 错误。未 push，CI 本次无新远端运行。

### 5.2 浏览器复核（headless Edge CDP，`file://` demo）

- 环境：Microsoft Edge `159.0.4402.55`（`--headless=new`，独立临时 profile，CDP port 9333），`file:///D:/Desktop/code/just%20a%20demo/ashare-quant-tauri/src/index.html`，运行时 `RUNTIME=demo`，demo 初始 5 只持仓、行情日期 2026-11-24；默认视口 1280×720 DPR 1。
- 输入方式：真实 CDP `Input.insertText` 写入草稿；`Input.imeSetComposition` 触发组合事件；原生 `confirm` 通过 `Page.javascriptDialogOpening`/`Page.handleJavaScriptDialog` 分别 dismiss/accept；后台刷新通过同页真实函数 `computeSignals()`、`loadMarket(true)`、`refreshHoldingsReadOnly({review:true})`、`applyAiProvidersState()`、`refreshAiSettingsReadOnly()`、`refreshResearchReadOnly()` 触发；纪律保存路径用 bridge 包装人为延迟 260ms 以验证进行中状态（不改生产代码）。
- 证据摘要（全部 PASS）：

| 检查 | 结果摘要 |
| --- | --- |
| demo boot | runtime demo；rows=5；marketDate=2026-11-24 |
| 持仓草稿输入 | value `3.99678`，输入框焦点 `hf-cost`，选区 `[4,4]`，sheetKind edit，弹层可滚动（500 高视口 maxScroll=118、scrollTop=30） |
| 持仓后台刷新 | 输入节点同一、sheet HTML 同一、overlay 打开、焦点/值/选区/scrollTop=30 保持、只读摘要有更新 |
| 持仓关闭确认取消/确认 | dismiss → closed=false，overlay 开、草稿/节点/焦点保持；accept → closed=true、overlay 关、sheetKind=null |
| AI 草稿输入 | 名称 `草稿档案-勿覆盖`、URL `https://api.deepseek.com/v1`、选区 `[8,16]`、焦点 ai-url、aiDirty=true、状态草稿同步、面板 scrollTop=40（maxScroll=230） |
| AI 后台/只读刷新 | 输入节点/HTML 同一、值/焦点/选区/scrollTop=40 保持、aiDirty=true、草稿保持 |
| AI 放弃确认取消 | confirm=false、aiDirty=true、草稿/编辑器节点与 HTML 保持、焦点仍在 URL |
| AI 确认放弃回滚 | confirm=true、aiDirty=false、草稿/编辑器回显已保存 `OpenCode Go（演示）` 与 `https://opencode.ai/zen/go/v1`，旧草稿不残留 |
| 纪律点击忙态 | 按钮 connected、焦点在按钮、aria-busy/aria-disabled=true、nativeDisabled=false、标签“确认” |
| 纪律后台刷新（保存中） | 260ms 延迟内仍 pending、同一按钮、`#discipline-body` HTML 同一、焦点保持、aria-busy=true、只读证据已更新（sentinel 复原）、卡片仍包含按钮 |
| 纪律保存完成 | `surplus_confirmed=true`、标签“撤销”、焦点落在同一键的新按钮、旧按钮断开、无残留 busy 属性 |
| 工作台 IME 组合中 | 值 `测试草稿caiwu`、选区 `[9,9]`、焦点在 textarea、composition start=1/update=1/end=0 |
| 工作台 computeSignals/行情刷新后 | 同一 textarea/HTML、焦点/值/选区/滚动保持、composition 仍 end=0、scope=stock、mode=reports |

- 截图（`docs/acceptance/shisui/render-boundary-2026-12-16/`）：
  - [01-holdings-edit-draft-after-background.png](01-holdings-edit-draft-after-background.png)（持仓编辑弹层草稿与焦点环）
  - [02-ai-draft-after-background.png](02-ai-draft-after-background.png)（AI 草稿与 URL 选区焦点）
  - [03-ai-confirmed-discard-rollback.png](03-ai-confirmed-discard-rollback.png)（确认放弃后回滚）
  - [04-discipline-save-after-background.png](04-discipline-save-after-background.png)（纪律保存后焦点在新“撤销”按钮）
  - [05-research-workbench-ime-after-background.png](05-research-workbench-ime-after-background.png)（工作台 IME 组合态仍高亮）

## 6. 未执行 / NOT_RUN 与边界

- 真实 Tauri WebView2 窗口、真实 Windows 输入法候选窗/OS 级 IME 会话（本次用 CDP `Input.imeSetComposition` 触发真实 DOM composition 事件，不是 OS 中文输入法）→ `NOT_RUN`。
- 浏览器经隔离 `--serve`（真实 Rust 服务/HTTP IPC）交互复核 → `NOT_RUN`；本次按任务允许的 `file://` demo 复核；服务端 smoke 另在 `scripts/test.ps1 -Smoke` 中通过（隔离/拒绝/401/403/CAS 等 API 边界）。
- 真实 Windows 原生 `confirm` 对话框样式/焦点行为（本次处理 headless Edge 的原生 JS 对话框事件，不是 Tauri/WebView2 宿主窗口）→ `NOT_RUN`。
- 真实多标签页并发/真实磁盘写盘/多用户；其他页面既有表单（如罗盘决策日志）未在本次重新做完整人工矩阵（其既有焦点/选区恢复逻辑未改）→ `NOT_RUN`。
- 后续新增表单必须遵循 `docs/rules/render-boundary.md`，否则静态/动态门禁不含未来 DOM；`computeSignals` 已无研报/报告页副作用，但未来消费信号的只读区需显式加入 `refreshSignalReadOnlyViews`/`refreshReadOnlyViews` 的正确分流。
- 说明：AI 网页预览中 API Key 输入框原生 disabled 且网页模式不保存 Key；本次针对名称/URL/模型草稿验证，服务/桌面版 Key 字段的保护逻辑与文本字段相同（DOM 不重建），未在真实桌面做 Key 输入专项。
