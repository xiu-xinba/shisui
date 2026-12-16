# 渲染边界硬规则（T3）

> 适用范围：`src/app.js` 及后续前端模块。目标：后台数据刷新不得破坏用户正在编辑的表单。本文是评审/提交的硬门槛；实现与验收见 `docs/PLAN.md` §12 T3 与 `docs/acceptance/shisui/render-boundary-2026-12-16/report.md`。

## 1. 术语与 DOM 约定

- **只读展示区**：只展示数据、不含可编辑控件的容器。必须标记 `data-render-readonly`（例如 `#holdings-summary-slot`、`#hold-rows`、`#research-summary-slot`、`#discipline-evidence`、`#ai-provider-list`、`#pf-review-body`）。容器自身不含 `input/textarea/select/[contenteditable]` 或 `[data-render-form]`。
- **表单编辑区**：包含用户可编辑控件的容器。必须标记 `data-render-form`（例如 `#holdings-search` 所在 `.hold-toolbar`、持仓编辑抽屉 `#sheet`、研报工作台 `#research-workbench`、`#discipline-card`、AI 编辑区 `#ai-provider-editor`）。表单区可与只读区同页，但必须是不同的 DOM 容器/子树；禁止把可编辑控件放进将被后台重绘的只读容器。
- **后台刷新**：不是用户当前明确发起的页面操作，却由异步/定时返回触发的数据与展示更新。包括顶栏刷新行情（`loadMarket`/`refreshMarket` 完成）、`commitHoldings` 的 `onChanged`、`computeSignals` 完成/失败、轮询结果、额度/组合审阅/健康检查等晚到 Promise。
- **显式重建**：用户主动进入/切换页面、切换页签、执行排序/搜索/清空、关闭弹层后的保存回调，以及经确认放弃草稿后的主题/分区切换。显式重建可以重建整页，但必须先过对应守卫（见 §4）。

## 2. 硬规则

1. **物理分离（R1）**：只读展示区与表单编辑区必须位于不同容器，不得共用同一个将被 `innerHTML` 重写的节点。表单区内部状态（输入值、勾选、按钮忙态）由表单自己持有，只读区不得用整段 HTML 覆盖它。
2. **后台只重绘只读区（R2）**：后台刷新只允许更新 `data-render-readonly` 容器；**严禁覆盖活动中的表单容器**，不得替换其 `innerHTML`、不得重设输入值/勾选状态、不得把表单节点挪出 DOM。
3. **统一写入口（R3）**：后台更新必须走 `writeReadOnlyHtml(el, html)`（内部调用 `ShisuiViewGuard.canRedrawReadOnly`）。只有同时满足：`el` 标记只读、不是表单、子树内无表单/可编辑控件、当前焦点不在 `el` 内，才允许写；否则返回 `false` 并保持旧 DOM 原样（宁可暂不刷新，不能破坏草稿）。写入时保留容器自身 `scrollTop/scrollLeft`。
4. **表单不被触碰（R4）**：不替换表单节点即自然保留草稿、焦点、`selectionStart/selectionEnd`、滚动位置与 IME 组合态；禁止为了刷新只读数据而先移除/重建表单再“恢复”焦点（IME 组合态无法可靠恢复）。若仅更新表单外的只读节点，当前输入框的选区/组合态必须保持。
5. **陈旧/不被接受的异步结果不得重绘（R5）**：异步结果应用前必须过代次/版本守卫（如 `signalGate.accept(req, holdingsRev)`、`seq`、`holdingsRev`/`refreshGen`、`quotaSeq`）。守卫拒绝时不得改业务状态，也不得触发任何当前页重绘；只允许最新且被接受的请求触发相应的只读刷新。
6. **只读刷新只限必要区域（R6）**：`computeSignals()` 完成只更新展示技术观察的只读区域（总览/持仓只读区）；不得重绘研报工作台、`#rw-fin-text`、AI 编辑区、纪律确认区或其它当前页表单。`loadMarket`/`loadHoldings` 的最终刷新同样按当前页只读路径分发：持仓更新只读槽位并保留搜索框/编辑抽屉；研判工作台不重绘；纪律清单只更新只读证据。
7. **只读区自身不承载编辑态（R7）**：不要把输入框、勾选按钮、文本域或表单按钮容器放进只读区。需要交互的控件属于表单区；表格行/摘要等只读展示可以包含只读操作入口（如打开详情），但更新时若焦点位于该容器内则跳过写入以保留焦点。
8. **验证闭环（R8）**：每次改动至少通过 `node --check` 相关文件、`tests/*.test.js` 全量、`scripts/test.ps1 -Smoke`（`TEST_OK`/`SMOKE_OK`），并在真实浏览器/隔离 `--serve` 演示中验证：输入未保存内容 → 触发后台刷新 → 草稿/焦点/选区/滚动/IME 保持。无浏览器证据不得声称手工验证通过。

## 3. 当前三处落实点

### 3.1 持仓编辑抽屉与持仓页

- 编辑/详情抽屉在 `#overlay` 的 `#sheet` 中，与 `#tab-holdings` 页面容器分离；`overlay.open` 时 `#app` 设置 `inert`，背景不可交互。
- 持仓页后台刷新走 `refreshHoldingsReadOnly({ review })`：只写 `#holdings-status-slot`、`#holdings-summary-slot`、`#hold-rows`、`#hold-notes-slot`、`#pf-review-body`（`data-render-readonly`）等只读槽位；搜索框所在 `.hold-toolbar` 标记 `data-render-form`，不重建。详情面板/详情弹层单独同步，编辑弹层 (`sheetKind === "edit"`) 不被触碰。
- 搜索监听使用实时信号视图（`renderHoldingsRows()` 每次从状态取数），避免只读刷新后旧闭包导致搜索用旧信号。
- 背景刷新绝不以 `renderHoldings()` 整页重绘替代；`renderHoldings()` 只用于显式进入页面、显式排序/清空、保存/删除后关闭弹层的显式回调。

### 3.2 AI 设置表单（模型设置）

- 只读区：`#ai-provider-list`、`#ai-provider-count`、额度网格/提示等；编辑区：`#ai-provider-editor`（单个 `data-render-form` 表单容器，含名称/URL/Key/模型输入与操作按钮）。
- `applyAiProvidersReadOnlyState()`/`refreshAiSettingsReadOnly()` 只更新只读清单与额度按钮说明，绝不触碰编辑区。
- `applyAiProvidersState(opts)` 的编辑区刷新由 `ShisuiViewGuard.canRedrawEditor({ force, dirty, activeInside })` 决定：有未保存草稿 `aiDirty=true` 或焦点仍在编辑区内时，默认跳过编辑区重绘（绝不能因后台异步返回替换输入节点）。只有在初始装载、用户选中已保存档案、用户确认放弃、保存成功、设为当前、复制/删除等显式且状态已重置的动作中才传 `forceEditor: true` 重建编辑区；`aiDraft` 在输入事件中持续同步。
- `confirmLeaveAiDirty()` 的“放弃=真正回滚”：用户确认放弃后 `discardAiDraft()` 先重置 `aiDraft/aiDirty`，再强制重绘编辑区回显磁盘值（Key 输入清空；不回显已存 Key）；用户取消则返回 `false`，DOM/草稿/焦点原样保留。

### 3.3 纪律勾选（研判 → 观察清单里的资金纪律确认）

- 说明：代码中资金纪律确认位于研判页「观察清单」页签的 `#discipline-card`（不是设置页）；沿用现有本地保存语义，不改命令或字段。
- 只读证据区 `#discipline-evidence`（市场观察/估值证据/纪律清单文本）标记 `data-render-readonly`；资金纪律确认表单 `#discipline-card` 标记 `data-render-form`，内部 `#discipline-body` 保存按钮/确认状态。
- 后台刷新只更新只读证据，不调用 `loadDiscipline()`、不重建 `#discipline-body`、不重设按钮状态。保存期间使用保存代次和 `aria-disabled` 忙态守卫（可见焦点仍在原按钮），不通过 `.disabled=true` 把焦点丢给 body；保存失败保留原状态并提示；保存成功后从磁盘重读表单，完成后把焦点还原到相同 `data-disc` 键的按钮。

## 4. 离开页面 / 主题切换 / 设置分区切换的存弃约定

| 场景 | 约定 | 实现 |
| --- | --- | --- |
| 离开有未保存草稿的 AI 设置（`navigate`/`selectSettingsSection`） | 先确认放弃；取消=留在原地，草稿/DOM/焦点保持；确认=丢弃内存草稿并回显已保存值后离开 | `needsAiLeaveConfirm()`/`confirmLeaveAiDirty()`；取消返回且不重绘，确认先 `discardAiDraft()` + `applyAiProvidersState({ forceEditor: true })` |
| 顶栏主题按钮/AI 设置切主题 | 同 AI 草稿守卫：确认放弃才切主题并重建；取消不切主题、不重绘、草稿保持 | `#btn-theme` 先 `confirmLeaveAiDirty()` 再 `applyTheme`；`applyTheme` 不改草稿 |
| 设置内部外观主题切换/跟随系统 | 仅在外观分区（不存在 AI 草稿）；自动系统主题用 `applyTheme(name, false)` 只更新主题令牌，不重绘任何页面/表单 | 外观面板显式重绘外观分区；`watchSystemTheme` 的 `rerender=false` |
| 持仓编辑/详情抽屉打开时 | `#app` inert，后台刷新只更新只读页；弹层不被覆盖。保存中/删除中拒绝关闭；有改动关闭先确认；确认关闭后才显式 `renderHoldings()` | `openSheet`/`requestCloseSheet`/`sheetCloseGuard`；`refreshHoldingsReadOnly` 不触碰 `#sheet` |
| 纪律确认保存中 | 不丢表单/不重置；离开/切主题/刷新若发生，保存仍完成后从磁盘重读；表单重建必须恢复同一确认键焦点 | 保存代次/`disciplineBusy`/`aria-disabled` 守卫；`loadDiscipline({ focusKey })` |
| 显式切换页签/页签内范围、排序/搜索/清空 | 用户主动操作可重建对应只读区域或页面；不借后台回调触发 | 允许显式 render；不改变草稿未被要求放弃时的保留语义（切换研报范围仍按现有规则作废草稿） |

## 5. 评审清单（提交前逐项勾）

- [ ] 后台异步完成的回调里没有对表单所在容器调用 `innerHTML =` / `replaceChildren` / 整页 `render*()`。
- [ ] 新增加的展示容器带 `data-render-readonly`；只读刷新走 `writeReadOnlyHtml`/`VM.canRedrawReadOnly`。
- [ ] 新增加的表单容器带 `data-render-form`；`innerHTML` 重建只发生在显式用户动作或确认放弃后。
- [ ] 异步回调开头有代次/版本守卫；未接受的旧响应不触发 DOM 写入或重绘。
- [ ] 测试覆盖：纯谓词、陈旧响应不重绘、表单/焦点/选区/滚动/IME 保留（Node 测试 + 浏览器/隔离 serve 手工或脚本证据）。
- [ ] 未把“刷新后恢复焦点/选区”当作替代“后台不覆盖表单”的理由；IME 组合态不可可靠“恢复”。
