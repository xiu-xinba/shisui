# UX 契约（UX-CONTRACT.md）

> 描述各组件的**归属、职责、状态与无障碍行为**，与代码一致。视觉尺寸见 [DESIGN.md](DESIGN.md)。

## 1. 样式归属

| 层 | 文件 | 职责 |
| --- | --- | --- |
| 令牌与基础组件 | `src/styles.css` | 主题令牌、间距/圆角/字号令牌、按钮/输入/卡片/sheet/图标/全局 `.pos/.neg` |
| 布局与页面 | `src/layout.css` | 应用骨架、侧栏/顶栏/底栏、总览/持仓/研判/设置/更新的页面级规则、密度与响应式 |
| 页面特有 | `src/research.css`、`src/quota.css` | 研判分栏、AI 额度卡片（少量补充规则） |

规则：禁止在页面级文件覆写全局组件的字面颜色/字号（图表运行时色除外）；新增组件先查 styles.css 是否已有等价类。

## 2. 导航与页面切换

- 侧栏 `nav-item[data-nav]`：`aria-current="page"` 标记当前页；AI 额度与设置的激活态由 `syncNavAria` 统一维护（设置含分区）。
- 切换页面：AI 配置未保存时先弹「放弃修改？」；切换后 pane 重置滚动并聚焦重建。
- 图表生命周期：离开研判页 dispose `idxChart`；弹层关闭 dispose `sheetChart`；`resizeCharts` 监听窗口变化。

## 3. 状态呈现（全应用统一）

| 状态 | 呈现 |
| --- | --- |
| 加载中 | 页面 loading 卡（spinner + 文案）；行情未就绪时总览/研判显示 loading 页 |
| 未知数据 | `—` 或明确文案（"数据不可用"、"数据日期未知"、"PE 数据不可用"），不用 0 或 50% 伪造 |
| 部分失败 | 明确列出失败数量与首条原因（如「N 只持仓未能计算信号（原因）」） |
| 旧数据 | 横幅「显示上次数据」+ 重试按钮；旧缓存回退日期显示在数据源说明 |
| 全部失败 | `marketFailurePage`（红色 sub + 错误卡 + 重试） |
| 进行中 | 信号/AI/OCR 均有可见 status（aria-live polite） |

## 4. 持仓数据流契约（1.2.8+）

- **提交队列**：新增/编辑/删除/导入全部经 `commitHoldings(op)` 串行执行；op 在执行时读取最新 `state.rows` 并返回 `{rows, error?, field?}`；落盘成功后才替换内存并 `bumpHoldingsRev()`。保存失败：磁盘与内存不变，弹层输入保留。
- **信号版本守卫**：`computeSignals()` 请求绑定 `(seq, rev)`；返回时 `seq !== state.signalReqSeq || rev !== state.holdingsRev` 即丢弃结果（成功或失败都不覆盖）。页面用 `signalsStale()` / `signalsLoading` 提示「持仓已变化 / 计算中」。
- **编辑精度**：表单显示原始数值（`String(Number(cost))`），只读展示才 `toFixed(3)`；`HM.normalizeRow` 把 null/"" 映射为 NaN（"未填写"≠"0"）。
- **导入日期**：文件导入的 `as_of` 只来自文件内容明确标注；`file_modified` 单独展示为「文件修改于」。

## 5. 弹层与草稿保护

- **sheet**（模态）：`openSheet/closeSheet/requestCloseSheet` 统一入口；`sheetCloseGuard` 由打开方注册（保存中拒绝关闭；有未保存修改弹确认；取消则保持原状）。焦点管理：打开记录 `lastFocused`，关闭归还；`inert` 隔离背景；Tab 循环在 sheet 内；Esc 走 `requestCloseSheet`（可取消），绝不绕过 guard。
- **代次作废**：`closeSheet()` 递增 `sheetSeq` / `aiReviewSeq` 并 `invalidateOcrRun()`——旧 OCR/AI 请求返回后不得回填新 DOM，也不得对新弹层发起新调用（AI 打开时捕获目标节点，等待后校验 `isConnected` + 代次）。
- **原生窗口 X**：Rust 拦截并转发 `app-close-requested`（exit/tray/ask）→ 前端先走 sheet 草稿保护（用户取消则窗口与草稿都保持），再执行退出/托盘/询问；「记住退出方式」不等于允许静默丢草稿。

## 6. 图表运行时色

- ECharts 主题色经 `THEMES[themeName]`（Proxy `C`）读取，随深/浅主题切换重渲染；`--up/--down` CSS 语义与 `THEMES.up/down` 一致（红涨绿跌）。
- reduced-motion 下图表动画时长置 0。

## 7. 键盘与无障碍

- 所有交互元素可 Tab 到达且 `:focus-visible` 有 2px 主色环；hover 提示不承载唯一信息。
- 行级可点击元素（总览关注项）有 `role="button" tabindex="0"` + Enter/Space 处理。
- 表单错误：错误容器 `role="alert"`，字段 `aria-describedby="hf-error"`，出错字段置 `aria-invalid="true"` 并聚焦。
- 状态提示：`role="status" aria-live="polite"`（导入状态、hold-notes、AI 状态、报告/数据面板消息）。
- 表格语义：持仓列表为 grid 行 + 可排序表头按钮；排序状态在 aria-label 说明当前方向。
- Esc 优先级：sheet 内 Esc 只作用于 sheet（先 guard）；无 sheet 时 Esc 退出全屏；Enter 在非交互焦点进入全屏。

## 8. 破坏性操作

- 删除持仓 / 清空全部缓存 / 覆盖保存等均需 `confirm()`；确认文案说明影响范围（含历史缓存）；失败不改变现有数据。

## 9. 已知边界（如实记录）

- 详情/导入目前仍使用模态 sheet（1.2.12 计划引入右侧非模态详情面板与大工作面导入，见 ROADMAP 于该版本 CHANGELOG）。
- 窗口 <1000px 时持仓表隐藏部分列（详情页保留全部指标）；未实现列自定义。
- 设计稿级视觉验收（多视口截图对比）尚未跑完，见 docs/acceptance 记录。
