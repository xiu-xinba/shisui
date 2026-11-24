# 拾穗前端页面架构（v1.3.14）

本文件是 1.3.14 起前端页面、状态与样式的落点约定。实现与本文不一致时，以交付报告记录的偏离项为准。
约束：无构建步骤、无框架、无新增前端依赖；前端仍是 `src/` 下的原生 HTML/CSS/JS，由 Tauri 直接加载。

## 1. 页面树与导航模型

```
应用壳
├─ 单栏 rail（#sidebar，216px / 折叠 56px）
│  ├─ 品牌（logo + 拾穗/持仓参谋）
│  ├─ 日期（年份、日号、月/周；折叠只留日号 + 月/周）
│  ├─ 分隔线
│  ├─ 工作台导航：总览 / 持仓 / 研判 / 每日研判
│  ├─ 弹性空白
│  ├─ 主题 / 设置（展开带文字，折叠 icon-only）
│  ├─ 版本号（折叠隐藏）
│  └─ 折叠按钮（aria-expanded / aria-controls="sidebar"）
├─ 工作区（#workspace）
│  ├─ 顶栏：面包屑 / 更新徽标 / 数据日期 / 刷新（设置页隐藏）
│  ├─ 主区（#main）：5 个 pane（overview / holdings / research / report / settings）
│  └─ 页脚：数据来源 / 免责声明 / 快捷键提示（设置页隐藏）
└─ 弹层（#overlay/#sheet）：模态 sheet 与宽屏详情面板
```

- 顶级内容页面为 4 个：总览、持仓、研判、每日研判；设置是第 5 个入口，进入后使用全幅设置工作面。
- 设置是单页 + 6 分区（外观 / 启动与托盘 / 快捷键与帮助 / 模型设置 / 数据与缓存 / 关于），分区切换不改变 URL 与页面级状态。
- 设置页 `#app[data-page="settings"]`：隐藏顶栏/页脚，`#workspace` 改为单行；`.settings-surface` 左列 204px 分区导航、右列面板最大内容宽 820px，两列独立滚动。离开设置恢复顶栏/页脚。
- rail 折叠状态存 `localStorage["cm-rail"]`（`expanded` / `collapsed`），启动时按 `applyRailState` 恢复；不按窗口宽度强制折叠。
- 模型设置分区内部是主从结构：左侧档案列表（252px），右侧编辑器；额度卡在两者下方独立成段，可折叠。

## 2. 各页职责、数据来源与入口

| 页面/分区 | 职责 | 数据来源（IPC/命令） | 入口 |
| --- | --- | --- | --- |
| 总览 | 市场温度、持仓概览、今日结论、风险 | `get_market`/`load_holdings`/`compute_signals`/AppStatus | 侧栏 |
| 持仓 | 列表、搜索排序、详情、导入/OCR | `load_holdings`、`save_holdings`、`parse_holdings_file`、`run_ocr` | 侧栏 |
| 研判 | 结论与六个证据分栏、研报工作台、AI 解读卡 | `get_market`、`get_portfolio_review`、`get_discipline`、研报命令 | 侧栏 |
| 每日研判 | 报告状态、最近报告、生成、任务开关 | `get_app_status`、`run_report_now`、`set_daily_task`、`reveal_report`、`open_folder` | 侧栏 |
| 设置·外观 | 主题三选（深色 / 浅色 / 跟随系统）+ 密度/动效 | localStorage | 设置入口 |
| 设置·启动与托盘 | 关闭行为、启动隐藏 | `get/save_app_prefs`、`get/set_start_hidden` | 设置分区 |
| 设置·快捷键与帮助 | 静态说明 | 无 | 设置分区 |
| 设置·模型设置 | 多档案 CRUD、当前档案、模型列表、额度卡 | `list_ai_providers`、`save_ai_provider`、`delete_ai_provider`、`set_active_ai_provider`、`fetch_ai_models`、`ai_chat`、`fetch_quotas` | 设置分区 |
| 设置·数据与缓存 | 缓存大小、清空、打开目录 | `get_app_status`、`clear_data_cache`、`open_folder` | 设置分区 |
| 设置·关于 | 版本、诊断复制、更新 | `get_app_status`、更新命令 | 设置分区 |
| AI 解读弹层 | 证据 → 可读解读；可选本次模型 | `list_ai_providers`、`ai_chat`、`save_ai_provider`（设为默认） | 总览/持仓「AI 解读」、研判页底部卡片 |
| 额度卡 | 四家套餐用量 | `fetch_quotas` | 模型设置分区（当前档案） |

## 3. 全局壳层与常驻控件归属

- **单栏 rail**：品牌、日期、四个顶级导航、主题/设置、版本与折叠按钮在同一条 rail；展开 216px、折叠 56px，折叠状态存 `localStorage["cm-rail"]`。折叠按钮的 `aria-expanded` 与「折叠侧栏/展开侧栏」标签同步；展开时箭头朝左，折叠时朝右。
- **日期**：`aria-hidden` 的展示信息；展开显示年份 + 日号 + 月/周，折叠只显示 26px 日号 + 月/周。日期跟随 `state.market.trade_date`，不随系统日期变化。
- **主题按钮**：快捷按钮只在显式深色/浅色之间切换（`quickTheme`），图标 moon/sun 表示当前实际色；「跟随系统」只在设置 → 外观里选择。跟随系统时 tooltip 显示「当前：跟随系统（实际色）· 点击切换到反色」，点快捷按钮会落到显式反色并退出跟随。实际窗口色仍由 `applyTheme` 解析后调用 `set_window_theme`。
- **更新徽标**：顶栏 `#btn-update-badge`，由 update-ui.js 管理；设置页因隐藏顶栏不显示，回到内容页恢复。
- **刷新**：顶栏 `#btn-refresh` 只刷新行情，不改变页面状态。
- 设置全幅时只隐藏 `#workspace-top` 与 `#workspace-foot`，rail 保留；离开设置恢复顶栏/页脚，其它页布局不变。

## 4. 状态归属表

| state 键 | 含义 | 真源 | 生命周期 | 失效/作废规则 |
| --- | --- | --- | --- | --- |
| `rows` / `holdingsRev` | 持仓行与版本 | holdings.json | 启动加载、增删改后递增 | 任何写操作刷新版本；AI/信号请求携带版本 |
| `market` / `marketError` | 行情快照 | 公开行情缓存 | 启动与刷新 | 失败保留旧快照并标日期 |
| `signals` / `signalsRev` | 技术观察 | compute_signals | 持仓变更后重算 | `signalsRev === holdingsRev` 才可用于 AI |
| `aiProviders` | 档案脱敏视图 | ai_config.json v2 | 进入模型设置、保存/删除/设当前后 | 后端返回视图覆盖；不含 Key |
| `aiSelectedId` | 左侧选中档案 | 前端 | 用户点击/删除回退 | 不存在时用 `pickSelection` 回退 |
| `aiDraft` | 编辑器草稿 | 前端 | 选中/新增/复制/保存 | 切换/离开/换主题前若 `aiDirty` 需确认 |
| `aiDirty` | 草稿未保存 | 前端 | 任一字段输入 | 保存/丢弃/成功切换后清零 |
| `aiBusy` | 档案请求进行中 | 前端 | 单次请求 | 防重复提交；按钮 busy |
| `aiQuotaOpen` | 额度段折叠 | 前端内存 | 用户切换 | 不持久化 |
| `aiModelsByBase` | 模型列表缓存 | fetch_ai_models | 拉取成功 | 以 Base URL 为键；换地址不串用 |
| `quotas` / `quotasAt` | 额度卡 | fetch_quotas | 打开面板/刷新 | 60 秒缓存；切当前档案或保存后置 0 |
| `settingsSection` | 当前设置分区 | 前端 | 点击分区/外部跳转；非法值（含旧 `report`）回退 `appearance` | 离开模型设置时草稿确认 |
| `themeMode` | dark/light/system | localStorage `cm-theme` | 启动与按钮循环 | system 时监听 matchMedia |
| rail 状态 | expanded/collapsed | localStorage `cm-rail` | 启动与折叠按钮 | 非 `collapsed` 一律按 `expanded` |

不可变约束：桌面版 Key 只存在后端 `ai_config.json`，前端视图只有 `has_key`；错误信息、日志与列表都不得出现 Key。网页预览没有模型调用，`save_ai_provider` 一律写空 `api_key`，视图 `has_key` 恒为 false，历史残留 Key 读取即清洗。

## 5. 组件与渲染约定

- 页面渲染统一 `panel.innerHTML = ...`，所有动态文本经 `esc()`；只允许代码生成的 HTML（图标、chip）走 `valueHtml` 通道。
- 异步回填必须 `isConnected` 守卫；请求期间按钮 busy；切换分区/主题/档案后旧请求结果丢弃（沿用 `seq`/`isConnected`/`aiBusy`）。
- 公共组件：
  - `pageHead()`：页面大标题；
  - `sheetHead()` + `openSheet()/closeSheet()`：模态弹层，焦点轮与 Esc 归还沿用；
  - `bindTabStrip()`：研判/设置 tablist 的 roving tabindex；
  - `bindModelPicker()`：模型输入框 + 箭头 + 可搜索 listbox（↑↓/Enter/Esc/搜索/点选），档案编辑器复用；
  - `aiProviderCard` / `aiProviderEditorHtml`：档案列表卡与编辑器；
  - `quota-grid`/`quota-card`：四家额度展示；
  - `report-band`：每日研判状态带。
- 事件绑定在每次渲染后重建；离开页面的 document 级监听用 `isConnected` 自解绑。

## 6. CSS 分层与文件职责

- `styles.css`：设计令牌（颜色/字体/间距/圆角）、基础控件（btn/chip/input）、深浅主题变量。
- `layout.css`：应用壳与 rail、工作区、全幅设置与各页布局、模型设置主从、响应式断点。
- `research.css`：研判页专用（证据条、分栏、样本注）。
- `quota.css`：额度卡。
- 新增样式优先追加到所属层；跨页组件放 `layout.css`；不再新增无引用的选择器。断点：≤1100px 模型设置主从改为单列；≤980px 内容区单列；rail 不按窗口宽度强制折叠，用户状态优先；沿用既有密度/动效属性。

## 7. 响应式与无障碍

- rail 图标按钮：折叠态仍保留 `title` + `aria-label`，focus-visible 2px 环；折叠按钮有 `aria-expanded`、`aria-controls="sidebar"` 与「折叠侧栏/展开侧栏」标签；切换后焦点留在按钮；不依赖 hover 传达状态。
- 设置全幅两列各自滚动；≤980px 仍保留左列分区，右列内容自适应，不产生横向滚动；分区按钮有 `aria-current="page"`。
- 档案列表：按钮组 + `aria-current="true"` 标记当前档案；选中态另有视觉边框；删除后焦点回到最近列表项或「新增」。
- 编辑器：所有输入有 `<label for>`；错误用 `#ai-editor-status`（role=status）播报；新增/复制后焦点落到名称输入。网页预览的 `#ai-key` 禁用并由 `aria-describedby` 关联说明。
- 模型选择器：combobox/listbox 语义、`aria-expanded`、`aria-activedescendant` 与键盘语义保持 1.3.12.4 行为。
- 额度段折叠按钮 `aria-expanded`/`aria-controls`；设置分区仍是按钮 + `aria-current`。
- 主题切换不改变布局；减少动效偏好仍全局生效。

## 8. 本轮迁移映射（旧 → 新）

| 旧结构（1.3.12.4） | 新结构（1.3.14） |
| --- | --- |
| 双列侧栏（48px 日期轨 + 214px 主栏） | 单栏 rail：展开 216px / 折叠 56px；`cm-rail` 记忆；≤880px 强制折叠规则删除 |
| 顶级页面 4 个（含设置） | 顶级页面 4 个：总览 / 持仓 / 研判 / 每日研判；设置改为全幅工作面 |
| 设置 7 分区（含每日研判） | 设置 6 分区（每日研判移回侧栏） |
| 设置页 `pageHead("设置")` + 卡片 | 全幅 `.settings-surface`：左列 204px 分区，右列面板最大 820px，两列独立滚动 |
| `ai_config.json = {base_url, model, api_key}` | `{version:2, active_id, providers:[{id,name,base_url,api_key,model,updated_at}]}`；读取旧结构自动迁移为 `id=default` |
| `get_ai_config` / `save_ai_config` | `list_ai_providers` / `save_ai_provider` / `delete_ai_provider` / `set_active_ai_provider`（旧命令删除） |
| `ai_chat(base_url, api_key, model)` | 增加可选 `provider_id`；留空用当前档案，显式参数仍覆盖 |
| `fetch_ai_models(base_url, api_key)` | 增加可选 `provider_id`；草稿可显式传 base/key |
| 单档案表单（Base URL/模型/Key） | 左列档案列表 + 右侧编辑器 + 新增预设弹层 + 复制/删除/设当前 |
| 侧栏底部「浅色模式」「设置」文字行 | rail 底部主题/设置：展开带文字，折叠 icon-only |
| 设置·外观「主题」三选 | 主题三选（深色/浅色/跟随系统）+ 密度/动效 |
| AI 解读默认模型从 `get_ai_config` 读取 | 从当前档案读取（名称 + 模型） |
| OpenCode 额度卡直读 ai_config.json v1 | 跟随当前档案（`core::ai_providers`） |
