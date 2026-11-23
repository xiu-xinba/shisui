# 拾穗前端页面架构（v1.3.13）

本文件是 1.3.13 起前端页面、状态与样式的落点约定。实现与本文不一致时，以交付报告记录的偏离项为准。
约束：无构建步骤、无框架、无新增前端依赖；前端仍是 `src/` 下的原生 HTML/CSS/JS，由 Tauri 直接加载。

## 1. 页面树与导航模型

```
应用壳
├─ 侧栏（#sidebar）
│  ├─ 日期轨 / 品牌
│  ├─ 工作台导航：总览 / 持仓 / 研判
│  └─ side-date（日期栏）：日期 + 底部竖排图标组（主题、设置）；side-bottom 仅版本号
├─ 工作区（#workspace）
│  ├─ 顶栏：面包屑 / 更新徽标 / 数据日期 / 刷新
│  ├─ 主区（#main）：4 个 pane（overview / holdings / research / settings）
│  └─ 页脚：数据来源 / 免责声明 / 快捷键提示
└─ 弹层（#overlay/#sheet）：模态 sheet 与宽屏详情面板
```

- 顶级页面仍为 4 个：总览、持仓、研判、设置。**不新增顶级导航**。
- 设置是单页 + 7 分区（外观 / 启动与托盘 / 快捷键与帮助 / 模型设置 / 每日研判 / 数据与缓存 / 关于），分区切换不改变 URL 与页面级状态。
- 模型设置分区内部是主从结构：左侧档案列表（252px），右侧编辑器；额度卡在两者下方独立成段，可折叠。

## 2. 各页职责、数据来源与入口

| 页面/分区 | 职责 | 数据来源（IPC/命令） | 入口 |
| --- | --- | --- | --- |
| 总览 | 市场温度、持仓概览、今日结论、风险 | `get_market`/`load_holdings`/`compute_signals`/AppStatus | 侧栏 |
| 持仓 | 列表、搜索排序、详情、导入/OCR | `load_holdings`、`save_holdings`、`parse_holdings_file`、`run_ocr` | 侧栏 |
| 研判 | 结论与六个证据分栏、研报工作台、AI 解读卡 | `get_market`、`get_portfolio_review`、`get_discipline`、研报命令 | 侧栏 |
| 设置·外观 | 主题三选（深色 / 浅色 / 跟随系统）+ 密度/动效 | localStorage | 侧栏设置 |
| 设置·启动与托盘 | 关闭行为、启动隐藏 | `get/save_app_prefs`、`get/set_start_hidden` | 设置分区 |
| 设置·快捷键与帮助 | 静态说明 | 无 | 设置分区 |
| 设置·模型设置 | 多档案 CRUD、当前档案、模型列表、额度卡 | `list_ai_providers`、`save_ai_provider`、`delete_ai_provider`、`set_active_ai_provider`、`fetch_ai_models`、`ai_chat`、`fetch_quotas` | 设置分区 |
| 设置·每日研判 | 报告状态、生成、任务开关 | `get_app_status`、`run_report_now`、`set_daily_task` | 设置分区 |
| 设置·数据与缓存 | 缓存大小、清空、打开目录 | `get_app_status`、`clear_data_cache`、`open_folder` | 设置分区 |
| 设置·关于 | 版本、诊断复制、更新 | `get_app_status`、更新命令 | 设置分区 |
| AI 解读弹层 | 证据 → 可读解读；可选本次模型 | `list_ai_providers`、`ai_chat`、`save_ai_provider`（设为默认） | 总览/持仓「AI 解读」、研判页底部卡片 |
| 额度卡 | 四家套餐用量 | `fetch_quotas` | 模型设置分区（当前档案） |

## 3. 全局壳层与常驻控件归属

- **日期栏底部图标组**：主题切换（`#btn-theme`）与设置（`[data-nav=settings]`）都在左侧 48px 日期栏（与日期同一列）底部竖排，icon-only 按钮保留 `title`/`aria-label`，focus-visible 环沿用 `.side-action` 规则；设置按钮在设置页保持 active。版本号仍在主栏底部。
- **主题按钮**：快捷按钮只在显式深色/浅色之间切换（`quickTheme`），图标 moon/sun 表示当前实际色；「跟随系统」只在设置 → 外观里选择。跟随系统时 tooltip 显示「当前：跟随系统（实际色）· 点击切换到反色」，点快捷按钮会落到显式反色并退出跟随。实际窗口色仍由 `applyTheme` 解析后调用 `set_window_theme`。
- **更新徽标**：顶栏 `#btn-update-badge`，由 update-ui.js 管理。
- **刷新**：顶栏 `#btn-refresh` 只刷新行情，不改变页面状态。
- 侧栏不再承载主题/设置的文字行；日期栏图标只做深/浅快捷切换，「跟随系统」与密度/动效在「外观」分区。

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
| `settingsSection` | 当前设置分区 | 前端 | 点击分区/外部跳转 | 离开模型设置时草稿确认 |
| `themeMode` | dark/light/system | localStorage `cm-theme` | 启动与按钮循环 | system 时监听 matchMedia |

不可变约束：Key 只存在后端 `ai_config.json`；前端视图只有 `has_key`；错误信息、日志与列表都不得出现 Key。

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
- `layout.css`：应用壳、侧栏、工作区、设置与各页布局、模型设置主从、响应式断点。
- `research.css`：研判页专用（证据条、分栏、样本注）。
- `quota.css`：额度卡。
- 新增样式优先追加到所属层；跨页组件放 `layout.css`；不再新增无引用的选择器。断点：≤1100px 模型设置主从改为单列；≤980px 侧栏收窄；沿用既有密度/动效属性。

## 7. 响应式与无障碍

- 侧栏图标按钮：`title` + `aria-label`，focus-visible 2px 环；不依赖 hover 传达状态。
- 档案列表：按钮组 + `aria-current="true"` 标记当前档案；选中态另有视觉边框；删除后焦点回到最近列表项或「新增」。
- 编辑器：所有输入有 `<label for>`；错误用 `#ai-editor-status`（role=status）播报；新增/复制后焦点落到名称输入。
- 模型选择器：combobox/listbox 语义、`aria-expanded`、`aria-activedescendant` 与键盘语义保持 1.3.12.4 行为。
- 额度段折叠按钮 `aria-expanded`/`aria-controls`；设置分区仍是按钮 + `aria-current`。
- 主题切换不改变布局；减少动效偏好仍全局生效。

## 8. 本轮迁移映射（旧 → 新）

| 旧结构（1.3.12.4） | 新结构（1.3.13） |
| --- | --- |
| `ai_config.json = {base_url, model, api_key}` | `{version:2, active_id, providers:[{id,name,base_url,api_key,model,updated_at}]}`；读取旧结构自动迁移为 `id=default` |
| `get_ai_config` / `save_ai_config` | `list_ai_providers` / `save_ai_provider` / `delete_ai_provider` / `set_active_ai_provider`（旧命令删除） |
| `ai_chat(base_url, api_key, model)` | 增加可选 `provider_id`；留空用当前档案，显式参数仍覆盖 |
| `fetch_ai_models(base_url, api_key)` | 增加可选 `provider_id`；草稿可显式传 base/key |
| 单档案表单（Base URL/模型/Key） | 左列档案列表 + 右侧编辑器 + 新增预设弹层 + 复制/删除/设当前 |
| 侧栏底部「浅色模式」「设置」文字行 | 左侧日期栏底部竖排图标组：深/浅快捷切换 + 设置 |
| 设置·外观「主题」三选 | 主题三选（深色/浅色/跟随系统）+ 密度/动效 |
| AI 解读默认模型从 `get_ai_config` 读取 | 从当前档案读取（名称 + 模型） |
| OpenCode 额度卡直读 ai_config.json v1 | 跟随当前档案（`core::ai_providers`） |
