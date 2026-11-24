# UX 契约（UX-CONTRACT.md）

> 描述各组件的**归属、职责、状态与无障碍行为**，与代码一致。视觉尺寸见 [DESIGN.md](DESIGN.md)。

## 1. 样式归属

| 层 | 文件 | 职责 |
| --- | --- | --- |
| 令牌与基础组件 | `src/styles.css` | 主题令牌、间距/圆角/字号令牌、按钮/输入/卡片/sheet/图标/全局 `.pos/.neg` |
| 布局与页面 | `src/layout.css` | 应用骨架、日期轨、页头、组合指标账簿、持仓表格与详情、设置、密度和响应式 |
| 页面特有 | `src/research.css`、`src/quota.css` | 市场与研报页签、证据与财报录入、额度卡和额度条 |

规则：禁止在页面级文件覆写全局组件的字面颜色/字号（图表运行时色除外）；新增组件先查 styles.css 是否已有等价类。

## 2. 导航与页面切换

- 侧栏 `nav-item[data-nav]`：`aria-current="page"` 标记当前页；AI 额度与设置的激活态由 `syncNavAria` 统一维护（设置含分区）。
- 切换页面：AI 配置未保存时先弹「放弃修改？」；切换后 pane 重置滚动并聚焦重建。
- 图表生命周期：离开研判页 dispose `idxChart`；弹层关闭 dispose `sheetChart`；`resizeCharts` 监听窗口变化。
- 研判有「市场研判」与「研报工作台」两种工作区。两级页签均支持方向键及 Home/End。行情失败时，工作台仍可解析本地财报或导入研报。

## 3. 状态呈现（全应用统一）

| 状态 | 呈现 |
| --- | --- |
| 加载中 | 独立的文字状态。总览和市场研判显示行情加载状态，研报工作台仍可进入 |
| 未知数据 | `—` 或明确文案（"数据不可用"、"数据日期未知"、"PE 数据不可用"），不用 0 或 50% 伪造 |
| 部分失败 | 明确列出失败数量与首条原因（如「N 只持仓未能计算信号（原因）」） |
| 旧数据 | 横幅「显示上次数据」+ 重试按钮；旧缓存回退日期显示在数据源说明 |
| 全部失败 | `marketFailurePage`（红色 sub + 错误卡 + 重试） |
| 进行中 | 信号/AI/OCR 均有可见 status（aria-live polite） |

## 4. 持仓数据流契约（1.2.8+）

- **提交队列**：新增/编辑/删除/导入全部经 `commitHoldings(op)` 串行执行；op 在执行时读取最新 `state.rows` 并返回 `{rows, error?, field?}`；落盘成功后才替换内存并 `bumpHoldingsRev()`。保存失败：磁盘与内存不变，弹层输入保留。
- **信号版本守卫**：`computeSignals()` 请求绑定 `(seq, rev)`；返回时 `seq !== state.signalReqSeq || rev !== state.holdingsRev` 即丢弃结果（成功或失败都不覆盖）。页面只通过 `RM.effectiveSignals(signals, signalsRev, holdingsRev)` 取数：`signalsRev !== holdingsRev` 时返回空数组，总览/列表/排序/详情/图表/组合汇总/模板/AI 请求都不得使用旧指标；页面显示「持仓已变化，技术观察待更新」与重算入口。
- **编辑精度**：表单显示原始数值（`String(Number(cost))`），只读展示才 `toFixed(3)`；`HM.normalizeRow` 把 null/"" 映射为 NaN（"未填写"≠"0"）。
- **导入日期**：文件导入的 `as_of` 只来自文件内容明确标注；`file_modified` 单独展示为「文件修改于」。

## 5. 弹层、面板与草稿保护

- **sheet**（模态）：`openSheet/closeSheet/requestCloseSheet` 统一入口；`sheetCloseGuard` 由打开方注册（保存中拒绝关闭；有未保存修改弹确认；取消则保持原状）。焦点管理：打开记录 `lastFocused`，关闭归还；`inert` 隔离背景；Tab 循环在 sheet 内；Esc 走 `requestCloseSheet`（可取消），绝不绕过 guard。`opts.max` 提供大工作面（导入，≤1080px 宽）。
- **详情面板**（非模态，D4）：内容视口 ≥1280px 时持仓详情在列表右侧停靠（`#detail-panel`，`role="region"`），列表保持可见与可操作；窄窗口回落到模态 sheet。Esc 优先级：弹层 > 详情面板 > 全屏；关闭面板后焦点归还触发行。离开持仓页自动收起。跨 1280 断点只迁移 `sheetKind="detail"`；导入/编辑/AI/更新等工作面不得被详情顶替，断点变化时保持原工作面与草稿。
- **代次作废**：`closeSheet()` 递增 `sheetSeq` / `aiReviewSeq` 并 `invalidateOcrRun()`——旧 OCR/AI 请求返回后不得回填新 DOM，也不得对新弹层发起新调用。AI 等待配置、发送前、返回时统一用 `view-guard.aiResultAllowed`（代次 + 持仓版本 + 信号版本 + 节点连接）判定，并额外要求 `state.sheetKind === "ai"`；任一变化即退出加载状态并明确提示，不发送/不回填旧内容。信号计算的版本守卫语义由共享模块 `view-guard.js` 提供（Node 测试直接执行生产模块）。
- **导入提交冻结**：点击「合并到持仓」即冻结当次预览与来源/日期；提交期间禁止重选文件、改预览、清空与关闭；文件解析/OCR 晚到不得换文件或重启合并；合并开始即作废旧解析代次。保存失败解除禁用、保留输入/错误/重试入口。动态「重新选择截图」入口同样受提交冻结守卫。
- **持仓加载门**：首次读取挂起、读取失败或未确认空表时，持仓页/总览显示加载/错误与重试；添加、导入、保存入口不得用内存空数组覆盖磁盘。
- **共享报价**：列表现价、浮盈、价格/浮盈排序、详情现价和总览市值都消费后端共享报价；报价缺失显示缺价，不用技术尾价兜底。详情把报价日期/来源与技术观察日期分开显示。
- **OCR 人工核对**：`requires_manual_review=true` 的行必须逐行勾选「已核对」后才允许合并；改动任一字段会重置该行确认。识别错码（基线 510300→510388）不得计为准确，未核对时第一次点合并只提示、不写盘。提交期间核对框与编辑控件一起冻结；勾选后计数即时重算。原图经 `read_ocr_preview` IPC 读回 data URL，仅允许 `APPDATA/ashare-quant/ocr_preview` 下的图片；失败时显示明确状态和重选入口。

## 6. 图表运行时色

- ECharts 在切换主题时读取 `src/styles.css` 的语义令牌映射；图表及界面的 `--up/--down` 均为红涨绿跌。
- reduced-motion 下图表动画时长置 0。

## 7. 键盘与无障碍

- 所有交互元素可 Tab 到达且 `:focus-visible` 有 2px 主色环；hover 提示不承载唯一信息。
- 总览关注项和持仓名称为原生按钮，均可用 Enter/Space 打开指定标的详情。
- 表单错误：错误容器 `role="alert"`，字段 `aria-describedby="hf-error"`，出错字段置 `aria-invalid="true"` 并聚焦。
- 状态提示：`role="status" aria-live="polite"`（导入状态、hold-notes、AI 状态、报告/数据面板消息）。
- 持仓账簿为原生表格，排序由表头按钮触发，当前列有 `aria-sort`。表内滚动区域可聚焦；窄窗可横向访问全部列。搜索清除后焦点归还输入框。
- 研报工作台使用证据按钮跳转到对应条目。切换范围作废挂起操作回填，修改财报草稿作废该草稿生成的快照。
- 财报格式使用原生 `select`，保留系统弹出列表和键盘行为。财报文本框使用共享 `textarea` 样式，随输入区提供可展开、可复制的当前格式示例。
- Esc 优先级：sheet 内 Esc 只作用于 sheet（先 guard）；无 sheet 时 Esc 退出全屏；Enter 在非交互焦点进入全屏。

## 8. 破坏性操作

- 删除持仓 / 清空全部缓存 / 覆盖保存等均需 `confirm()`；确认文案说明影响范围（含历史缓存）；失败不改变现有数据。

## 9. 已知边界（如实记录）

- 详情面板在 <1280px 窗口回落为模态 sheet。持仓表格可横向滚动。
- 详情面板/持仓首屏的 125%、150% 显示缩放与真实 WebView2 截图本轮未全部执行，见 docs/acceptance/shisui/attempt-06 记录；模拟布局与生产 CSS 规则分开登记。
- 竞态守卫的 Node 测试执行生产 `view-guard.js`；app.js 侧 `computeSignals` 与守卫的接线由生产守卫函数 + Node 重放覆盖，尚无浏览器自动化验证。
- 「最近报告」只做资源管理器定位（选中文件），不在应用内打开 Markdown。
- 行情缺失时界面显示「—」，但价值研判模块仍使用后端快照数值，缺失分量暂不参与其可用性判定。
