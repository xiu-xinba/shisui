# 拾穗（Shisui）全界面排版深度审查与修复报告（2026-12-25）

## 1. 基线与审计环境

- **审查日期**：2026-12-25
- **基线提交**：`1e6dae4`（`main` 与 `origin/main` 同步，版本口径 `1.5.7.7`，工作树干净）
- **代码修复提交**：`0d448f4`（`fix(ui): resolve layout overflows, chart rail-resize and advisor panel styling`）
- **文档同步与报告提交**：本报告所在 `docs(ui)` 提交（未升版本号、未 push/tag/Release、未触碰 `E:\Shisui` 与真实 `%APPDATA%\ashare-quant`）
- **浏览器运行时与数据隔离**：
  1. **隔离 Demo 网页预览**（`file:///.../src/index.html` + `web-fixtures.js`）：使用 headless Microsoft Edge (`--headless=new`) + CDP、独立临时 `--user-data-dir`，不读写真实数据库、不发起真实网络/AI 请求，跑完全部 72 项页面/视口/断点/状态探针，退出后自动清理进程与临时目录。
  2. **隔离 `--serve-web` 实测**（`src-tauri/target/debug/shisui.exe --serve-web --no-open --port 0`）：通过独立临时 `APPDATA`（位于 git-ignored `target/serve-layout-audit-*`）实测真实嵌入资产、113 字符 Windows 数据路径、`settings → data`、`settings → advisor`（含 `custom_cli`）与 `settings → about`，退出后自动清理进程与临时目录。
  3. **全量隔离测试门禁**：`scripts/test.ps1 -Smoke` 在独立临时 `APPDATA` 下运行，覆盖版本一致性、无隐藏 PowerShell 守卫、安装器自检、`cargo clippy -D warnings`、657 项 Rust 单测、238 项 Node 前端与契约单测、`smoke_release.ps1` 与 `test_serve_web.ps1`。

## 2. 审计覆盖矩阵

- **顶级页面（6/6）**：总览 `overview`、持仓 `holdings`（含表格 + ≥1280 停靠详情面板 + 1279 断点回落 + 新增编辑弹层 + 导入弹层）、研判 `research`（全部 5 个子工作区：市场研判 / 研报工作台 / 沪深300研究 / 上证50研究 / 海外观察；含情绪量能 ECharts）、罗盘 `compass`（六指数列表 + 四问面板 sticky/堆叠）、每日研判 `report`（≥1280 双栏 + <1280 双页签 + 多轮超长文本/代码/URL 压测）、设置 `settings`（全部 7 个分区：外观与显示 / 启动与托盘 / AI 模型与额度 / 投顾引擎与画像 × 3 子页签 / 数据与本地库 / 快捷键与术语 / 更新与关于）。
- **视口与断点矩阵**：
  - 标准与 DPI 缩放等效 CSS 视口：`980×640`、`1280×720`（1920@150% 模拟）、`1280×820`、`1366×768`、`1440×900`、`1536×864`（1920@125% 模拟）、`1920×1080`。
  - 断点临界对：`680`/`681`、`720`/`721`、`860`/`861`、`980`、`1100`/`1101`、`1279`/`1280`。
- **主题、密度与外壳状态**：深色、浅色、紧凑密度（`data-density="compact"`）、侧栏展开（`216px`）与折叠（`56px`）。

## 3. 分级问题单与闭环状态

汇总统计：**P0：0 项；P1：5 项（5/5 已修复并复测闭环）；P2：7 项（7/7 已修复并复测闭环）；P3 / 已知边界：2 项（保留登记）**。

| ID | 级别 | 页面 / 模块 | 复现条件与修复前实测证据 | 根因 | 修复措施与改动文件 | 复测状态 |
| --- | --- | --- | --- | --- | --- | --- |
| `UI-01` | **P1** | 每日研判 · 投顾追问 | `1280×820` 空态 `bottom=834>820`；`1280×720` 多轮压测高度 `763px`、`bottom=1153>720`，输入框与发送按钮被推出屏外（见 `before-report-stress-chat-1280x720.png`） | `.advisor-chat-card` 设 `position: sticky; top: 12px` 但无 `max-height`，且 `.advisor-chat-messages` 固定 `max-height: 440px` | `src/layout.css`：≥1280px 设 `top: 0; max-height: calc(100dvh - 150px)`，消息区改为 `flex: 1 1 auto; min-height: 110px; overflow-y: auto`，输入区 `flex: none` 常驻底部 | **已修复**（`763px → 570px`，完整适配视口） |
| `UI-02` | **P1** | 研判 / 持仓 · ECharts | `1280×820` 折叠侧栏（216→56px）后，`#idx-chart` canvas 停留在 `944px`，宿主已扩至 `1104px`（`delta=-160px` 空白断层） | `applyRailState()` 未调用 `resizeCharts()`，且未在 `0.18s` 网格过渡结束后补算 | `src/app.js`：`applyRailState()` 立即 `requestAnimationFrame(resizeCharts)` 并设 `210ms` 防抖补算 | **已修复**（`delta=-160 → 0`，`1104px == 1104px`） |
| `UI-03` | **P1** | 研判 · 沪深300 / 上证50 / 海外观察 | 海外观察「海外核心指数 / QDII ETF」表格单元格内边距 `0px`，表头「收盘点位 / 1日变动 / 20日变动」紧贴粘连；三页 `<ul>` 左内边距 `0px`，圆点探出卡片左边界（见 `before-rs-overseas-1280.png`、`before-rs-sse50-1280.png`） | `styles.css` 全局重置 `* { margin: 0; padding: 0; }`，研判只读证据卡未定义 `.table-scroll table`、`> h3` 与 `ul` 规则 | `src/research.css`：在 `#tab-research .rs-card` 下补充原生数据表内边距（`9px 12px`）、行线、表头底色、右对齐 `.num`、宋体 `> h3` 与 `ul` `padding-left: 18px` | **已修复**（`unstyled` 计数 `8 → 0`） |
| `UI-04` | **P1** | 研判 · 市场研判 | `980×640` 实测 `.research-tabs` 顶边 `top=333px`，超过 `UX-CONTRACT.md` §11 预算 `≤330px` | 字体行高升级至 `1.6` 后，页签上方留白累计高出约 `6px` | `src/research.css`：保留既有测试断言的 `.research-mode { margin-bottom: 8px }` 与 `.research-summary { padding: 8px 14px }`，收紧 `#tab-research .research-tabs-wrap { margin: 4px 0 8px }` | **已修复**（`333px → 327px ≤ 330px`） |
| `UI-05` | **P1** | 设置 · 投顾引擎与画像 | ① AppSwitcher 与主舞台间出现 ~54px 空洞（空 `#advisor-install-progress` 与空 `#advisor-engines-msg` 触发双倍 gap + `margin-top`）；② `custom_cli` 渲染空 `.cc-lifecycle-bar`；③ `.chip-warn`/`.chip-muted` 缺全局样式致「未安装 / 内置」退化为裸文本；④ `861–1100px` `重新探测` 挤压 2×2 卡片（见 `before-set-advisor-engines-light-1280.png`、`before-serve-settings-advisor-custom-1280.png`、`before-set-advisor-861.png`） | 空状态节点未 `:empty { display: none }`；全局缺少语义 chip 变体；`≤1100px` 未将 `.cc-switcher-bar` 转为纵向 | `src/styles.css` 补齐 `.chip-ok/.chip-warn/.chip-info/.chip-muted`；`src/layout.css` 隐藏空状态/流式槽位并调整 `≤1100px` `.cc-switcher-bar`；`src/app.js` 桌面端无按钮时不渲染空 `.cc-lifecycle-bar` | **已修复**（空洞与空条带消失、状态印章统一） |
| `UI-06` | **P2** | 总览 `overview` | 全部 16 个视口探针 `.ov-focus-list` 溢出 `+8px`；`681×720` 临界宽度下 `dd.ledger-note` 溢出 `109>106` | `.ov-focus` 使用 `width: calc(100% + 16px); margin-inline: -8px;`；`.ledger-note` 仅设 `word-break: keep-all` 未加极窄折行兜底 | `src/layout.css`：`.ov-focus` 改为 `width: 100%; margin-inline: 0;`；`.ledger-note` 增加 `overflow-wrap: anywhere` | **已修复**（总览溢出 `16/16 → 0/16`，`681px` 溢出 `2 → 0`） |
| `UI-07` | **P2** | 每日研判 `report` | 快捷追问 `.advisor-quick-chip` 为 `999px` 椭圆胶囊，违背全站 `2px` 印章规范；「新对话」无边框而「删除」有边框；断点 `1279px` 与 `research.css` `1279.98px` 不对齐 | 历史硬编码 `border-radius: 999px` 与 `.btn-quiet` 混用 | `src/layout.css`：`border-radius: var(--radius-pill)`、断点统一 `1279.98px`；`src/app.js` 统一会话栏次按钮为 `.btn btn-sm` | **已修复**（`border-radius: 999px → 2px`） |
| `UI-08` | **P2** | 设置 · 投顾子页签与路径 | `.cc-subtabs` 负上边距 `-6px` 且缺横向滚动保护；`.cc-engine-stage` / `.cc-style-master-detail` `overflow: hidden` 裁切焦点环；`.cc-path-code` 省略号截断长路径且不可选中 | 负边距与 `overflow: hidden` 副作用 | `src/layout.css`：`.cc-subtabs` 改为 `margin: 0 0 18px; overflow-x: auto; scrollbar-width: none`，焦点 `outline-offset: -2px`；移除舞台 `overflow: hidden`；`.cc-path-code` 换行可读且 `user-select: text` | **已修复** |
| `UI-09` | **P2** | 设置 · 数据与本地库 | 2 列 `.report-status` 最后一行左列有底线、右列无底线（见 `before-set-data-1280.png`） | `.rs-kv:last-child { border-bottom: 0 }` 只去掉右列，左列保留底线 | `src/layout.css`：为 2 列网格补充 `:nth-last-child(2):nth-child(odd)` 与 `.data-path-row ~ .rs-kv:nth-last-child(2)` 去底线，并在 `≤680px` 单列时恢复 | **已修复**（见 `after-set-data-1280.png`） |
| `UI-10` | **P2** | 样式归属、字体角色与窄屏设置栏 | `layout.css` `.chip.no` 含字面色回退 `#c0392b`；`.rw-ev-main b` 与 `.update-version-row` 缺 `--num` 表格体；`≤860px` 横向 `.settings-nav` 激活态仍为左侧竖条 | 历史遗留样式细节 | `src/layout.css` / `src/research.css`：移除 `#c0392b`、补齐 `--num` + `tabular-nums lining-nums`、`≤860px` 横向导航激活态改为底线 `inset 0 -2px 0 var(--accent-ink)` | **已修复** |
| `UI-11` | **P2** | 设置 · 投顾画像与风格库 | `.cc-profile-stage` 2 列网格与补充说明间距依赖行内样式；`+ 新建自定义风格` 与 `custom_cli` 按钮缺少细线边框锚点 | `.btn-quiet` 去除了次按钮边框 | `src/layout.css` / `src/app.js`：统一 `.settings-grid` 间距并改用标准 `.btn btn-sm` | **已修复** |
| `UI-12` | **P2** | 契约文档漂移 | `DESIGN.md` 第 46/67/69 行残留 `34px/30px/28px`（代码为 `32px/29px/26px`）；`UX-CONTRACT.md` 研判漏列「海外观察」，§11 残留旧「不在应用内打开报告」描述 | 历次迭代后文档局部未同步 | 同步修正 `DESIGN.md` 与 `UX-CONTRACT.md`，使文档与当前代码事实一致 | **已修复** |
| `UI-13` | **P3** | 已知紧凑边界 | `980×640` 更新弹层与导入预览首次渲染底部留白紧凑（滚动到底后完整可见） | 既有 `UX-CONTRACT.md` §11 已登记边界 | 保留观察，未破坏既有滚动与焦点契约 | **保留（已知边界）** |
| `UI-14` | **P3** | 真实桌面系统态 | 真实 WebView2 125%/150% DPI、系统 IME 组合输入、OS 屏幕阅读器、原生文件对话框与真实更新安装 | 无头 Edge 无法覆盖原生壳与系统输入法 | 见 §6 `NOT_RUN` 表格 | **NOT_RUN** |

## 4. 修复前后关键度量与截图对比

| 检查项 | 视口 | 修复前（`1e6dae4`） | 修复后（`0d448f4`） | 对比截图 |
| --- | --- | --- | --- | --- |
| 总览 `.ov-focus-list` 横向溢出（全 16 视口） | `680`–`1920` | `16/16` 溢出 `+8px` | **`0/16`（0px）** | — |
| 总览 `681px` 断点临界 `dd.ledger-note` | `681×720` | 溢出 `109 > 106`（总异常 2） | **0 溢出（总异常 0）** | — |
| 研判 `980×640` 首屏预算（`.research-tabs` top） | `980×640` | `333px`（超 `≤330px` 预算） | **`327px`（达标）** | — |
| 侧栏折叠后 ECharts `#idx-chart` 宽度匹配 | `1280×820` | `canvas=944 / host=1104`（`delta=-160px`） | **`canvas=1104 / host=1104`（`delta=0`）** | — |
| 研判 · 海外观察表格与列表缩进 | `1280×820` | 单元格 `0px` 内边距粘连、列表无缩进 | 单元格 `9px 12px`、行线清晰、列表 `18px` 缩进 | `screens/before-rs-overseas-1280.png` → `screens/after-rs-overseas-1280.png` |
| 研判 · 上证50 证据卡列表圆点 | `1280×820` | 圆点探出卡片左边界 | 完整缩进在卡片正文内 | `screens/before-rs-sse50-1280.png` → `screens/after-rs-sse50-1280.png` |
| 每日研判 · 多轮追问 Sticky 卡高度 & 快捷芯片圆角 | `1280×720` | 卡高 `763px`（`bottom=1153`）、芯片 `999px` | **卡高 `570px`（`calc(100dvh - 150px)`）、芯片 `2px`** | `screens/before-report-stress-chat-1280x720.png` → `screens/after-report-stress-chat-1280x720.png` |
| 设置 · 投顾引擎与画像（空洞 / 印章 / 861px 回流） | `1280×820` / `861×720` | 54px 空洞、裸文本「未安装」、861px 挤压 2×2 | 14px 均匀间距、印章徽标完整、861px 2×2 满宽 | `screens/before-set-advisor-engines-light-1280.png` → `screens/after-set-advisor-engines-light-1280.png`；`screens/before-set-advisor-861.png` → `screens/after-set-advisor-861.png` |
| 设置 · 投顾 `custom_cli`（隔离 `--serve-web`） | `1280×820` | 空操作条、按钮无边框锚点 | 提示条与输入行紧凑，按钮层级统一 | `screens/before-serve-settings-advisor-custom-1280.png` → `screens/after-serve-settings-advisor-custom-1280.png` |
| 设置 · 数据与本地库 2 列底线对齐 | `1280×820` | 左列有底线、右列无底线 | 双列底线齐平无悬空半线 | `screens/before-set-data-1280.png` → `screens/after-set-data-1280.png` |

> 说明：文档同步修正（`UI-12`）的原因在于当前 `src/styles.css` 与 `src/app.js` 已确立 `32px / 29px / 26px` 标题阶梯、5 个研判子工作区与软件内研报阅读器为现行产品事实，同步更新 `DESIGN.md` 与 `UX-CONTRACT.md` 以消除契约文档的历史漂移，未改变任何运行期交互契约。

## 5. 改动文件与验证结果

- **代码改动（`0d448f4`）**：`src/styles.css`、`src/layout.css`、`src/research.css`、`src/app.js`
- **文档改动**：`DESIGN.md`、`UX-CONTRACT.md`、`docs/acceptance/shisui/ui-layout-audit-2026-12-25/report.md` 及 `screens/*.png`（14 张前后对比截图）
- **验证门禁结果**：
  - `node --check src/app.js`：通过
  - `node --test tests/*.test.js`（13 个测试文件，含 `contract-sync.test.js`、`ui-security.test.js`、`advisor-model.test.js`）：**238/238 通过，0 失败**
  - `pwsh -NoProfile -File scripts/check_no_hidden_powershell.ps1`：`NO_HIDDEN_POWERSHELL_OK`
  - 隔离 `APPDATA` 全量门禁 `pwsh -NoProfile -File scripts/test.ps1 -Smoke`：**`TEST_OK`**（版本一致性、`cargo clippy -D warnings`、657 Rust 单测、16 setup-helper 测试、238 Node 单测、`SMOKE_OK`、`SERVE_WEB_PROCESS_TEST_OK`）
  - 隔离 headless Edge 72 项全界面复测 + 隔离 `--serve-web` 复测：`CONSOLE_ERRORS=0`、`docOverflow=0`、`paneOverflow=0`

## 6. 未验证项（NOT_RUN）

| 项目 | 未运行原因 | 所需验证条件 | 残余风险 |
| --- | --- | --- | --- |
| 真实 Windows WebView2 125% / 150% 系统 DPI 缩放 | 无头 Edge 仅以缩窄 CSS 视口（`1536×864` / `1280×720`）模拟，非真实 WebView2 窗口合成器 | 在 Windows 显示设置 125% / 150% 下启动桌面版 `Shisui.exe` 目测 | 次像素边框清晰度与高分屏字体渲染轻微差异 |
| 真实中文 IME 组合态与后台刷新并发 | 自动化脚本未注入真实系统输入法候选框 | 手工在持仓搜索、AI 编辑框与投顾输入框打开微软拼音/搜狗输入法输入时触发刷新 | 低（已受 T3 渲染边界与 `data-render-form` 静态/单测保护） |
| OS 屏幕阅读器（Narrator / NVDA）朗读路径 | 无桌面辅助技术自动化驱动 | 在 Windows 开启 Narrator 逐页 Tab/箭头导航核对播报 | 中低（ARIA 属性与焦点环已按契约保留） |
| Windows 高对比度模式（`forced-colors: active`）实机观感 | 未在系统级切换 Windows 对比度主题 | 在系统辅助功能中开启高对比度主题复核桌面窗体 | 低（保留 `:focus-visible { outline-color: Highlight }` 与语义边框） |
| 真实原生文件对话框 / 截图 OCR / 计划任务 / 更新安装 | 遵守隔离与只读真实用户数据约束，不触发真实安装器与真实 `%APPDATA%` | 打包后由用户在桌面版按需验证 | 低（本次未修改后端命令、安装器与更新链） |
