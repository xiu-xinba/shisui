# 拾穗 v1.3.12 · 「AI」信息架构重构 + 设置补齐 · 交付报告

- 需求：任务书【重构「AI」信息架构 + 补齐设置基础项】（A1–A6 / B1–B6 必做，C 类只提案）。
- 构建：Shisui-Setup-1.3.12.exe 24,839,931B SHA256 `46cc595411c292f77b121a9400a5a85562bea65f51a076e525d52cbb81de4fe0`；内嵌 Shisui.exe `9127f696…`（7z 验证，FileVersion 1.3.12.0）。
- 发布：latest.json → **1.3.12**（本机更新源，commit `5ddee3965601784182d39170a7426d31a50b0d66`，与 -ExpectedCommit 校验一致）。
- 功能轮：三段 1.3.12（`installer/version.4th` = 0）。

## 1. 改动文件清单与关键 diff

| 文件 | 改动 |
| --- | --- |
| `src/index.html` | 侧栏 AI 按钮 `data-nav="settings" data-section="quota"` → `data-nav="ai"` 文案「AI 工作台」；新增 `<section id="tab-ai" class="pane" data-page="AI 工作台">` |
| `src/app.js` | PAGE_META.ai；navigate/syncNavAria 去 quota 特判；renderAiPage（两标签：模型与套餐 / AI 解读，research-tabs 视觉与 role=tablist/tabpanel ARIA）；模型配置表单迁移 + 「获取模型」（busy 防重复、datalist 下拉 + 手输双模式、失败保留手输）；额度卡整体迁移（loadQuotas/renderQuotaCards 复用渲染）；AI 解读弹层「本次模型」预选 + 「设为默认」；aiDirty 离开确认迁到 AI 页（页面/分区/主题切换前）；设置分区表去 ai/quota、加 tray/keys；renderAboutPanel 关闭行为迁出 + 复制诊断信息 + 打开数据目录；renderDataPanel + 打开报告目录；主题三选 dark/light/system（matchMedia 监听即时切换，侧栏按钮仍显式切换并覆盖） |
| `src-tauri/src/core/ai_models.rs`（新） | `parse_models_list` 纯解析：{data:[{id}]} / {models:[{id\|name}]} / 裸数组，去重排序，空/非法结构明确中文错误 |
| `src-tauri/src/main.rs` | `fetch_ai_models(baseUrl, apiKey)`（留空回退已存配置；http/https 校验；15s 超时；20MB 上限；401/403→Key 无效、404→不支持列表请手填、4xx/5xx→带状态码；错误不含 Key）；`get_start_hidden` / `set_start_hidden`；setup 按 `start_hidden` 决定是否 show（restore 照常，托盘/单实例唤起不变） |
| `src-tauri/src/core/app_prefs.rs` | `start_hidden: bool`（serde default）+ 读取/写入（PREFS_LOCK 读改写 + write_atomic）；测试 roundtrip + 三字段共存 |
| `installer/setup.nsi` | 回退版本 1.3.12 / 1.3.12.0 |
| `installer/version.4th` | 0 |
| `README.md`、`installer/payload/README.txt` | 侧栏/设置分区/AI 隐私口径/关闭行为位置同步；「AI 额度」语义改为 AI 工作台内套餐额度 |
| `CHANGELOG.md` | 1.3.12 条目 |

## 2. 新增命令 / 状态流 / 迁移映射

- 新命令：`fetch_ai_models`、`get_start_hidden`、`set_start_hidden`。
- 状态流：AI 页 `state.aiTab`（models/review）+ `state.aiModelsByBase`（按 base_url 内存缓存）+ `aiModelsLoading`；弹层预选视图（有列表时）→ 开始解读 → 生成（守卫：sheetKind=ai、VM.aiResultAllowed 的代次/holdingsRev/signalsRev 全部不变）→ 结果区「设为默认」（save_ai_config，Key 留空=保留）。
- 迁移映射：侧栏「AI 额度」→「AI 工作台」；设置→AI 模型 → AI 工作台·模型与套餐；设置→AI 额度 → AI 工作台·模型套餐额度；解读弹层「去设置 AI 模型/检查 AI 设置」→ `navigate("ai")`；设置→关于 的关闭行为 → 设置→启动与托盘。grep 确认 `section: "ai"/"quota"`、`data-section="quota"` 清零。

## 3. 测试输出

- `scripts/test.ps1`：**TEST_OK**——Rust **202 passed / 0 failed**（含 ai_models 5 项解析单测、start_hidden 共存测试）、Node 36 passed、clippy `-D warnings` 清零、check_versions OK（setup.nsi 回退 1.3.12.0）、六项安装器自检全绿。
- `node --check src/app.js` / `src/holdings-model.js` 通过。

## 4. UI 验证（UI_REAL，隔离 APPDATA + CDP 无干扰采集）

- AI 工作台：两标签渲染 ✓；表单三字段 + 获取模型 + 保存/测试 ✓；四张额度卡 ✓（截图 `docs/design/polish-ai/ai-workbench-models-1440-dark.png`）；AI 解读标签默认模型/隐私说明/打开按钮 ✓；无 Key 环境实测错误路径「获取失败：尚未配置 API Key…可手动输入」✓（`ai-workbench-fetch-error.png`）；脏表单离开确认真实触发（CDP 自动化点导航时被 confirm 拦住，行为符合 A5）✓
- 设置：新分区 启动与托盘（关闭行为 + 启动隐藏开关，命令链实测「已开启：下次启动最小化到托盘」）✓、快捷键与帮助 ✓（`settings-tray-1440-dark.png`）
- before/after 对比图：`docs/design/polish-ai/compare-ai-workbench.png`（迁移映射：设置·AI 模型/额度 → AI 工作台）、`compare-settings-tray.png`（新增分区）
- 无法本轮验证：**真实 Key 的获取模型成功路径**（隔离环境无 Key，不引入真实 Key）——拉取成功路径由纯函数单测覆盖，端到端待你在真实配置上点「获取模型」验证。

## 5. C 类提案（只提案，未实现）

| 项 | 价值 | 要点 | 风险/工作量 | 新依赖 |
| --- | --- | --- | --- | --- |
| 备份/恢复 | 换机/重装一键还原配置与持仓 | 导出 app_prefs + ai_config + holdings 打包；恢复前校验 | 含 Key 导出需口令加密；M | 无 |
| 重置全部设置 | 排障利器 | 删 app_prefs/ai_config + 二次确认（持仓/报告不动） | 误触丢配置；S | 无 |
| 网络代理 | 代理环境访问 AI/行情 | ureq 原生支持 proxy 配置；设置页三项输入 | 凭据传递/测试矩阵；M | 无 |
| 系统通知 | 报告完成/更新提醒 | tauri-plugin-notification | 新依赖+权限；M | **是** |
| 自动刷新间隔 | 盘中自动轮询 | 间隔选择 + 前台判定 + 与当日缓存语义协调 | 请求频率设计；S–M | 无 |
| 开机自启 | 托盘常驻场景 | 注册表 Run 键（ASCII 路径已满足）或 autostart 插件 | 与「启动隐藏」联动；S | 插件方案是 |

## 6. 已知残余与风险

- `fetch_ai_models` 成功路径未在真实 Key 下端到端跑过（见上）；解析与错误路径有单测/实机错误路径覆盖。
- 「跟随系统」的系统主题切换实时性未在真实系统切换下验证（CDP 无法模拟 OS 深浅切换）；matchMedia 逻辑已按标准 API 实现。
- `/UPDATEVIEW` 可视安装窗口（1.3.9 引入）仍待下次真实更新时实机观察。
- AI 工作台沿用侧栏 sparkle 图标；未新增图标资源。
- 安全口径保持：get_ai_config 不回传 Key；save 留空保留；fetch/解析/错误全部不携带 Key；未新增依赖、未改 CSP/权限/签名/升级逻辑。

## 追加（1.3.12.1）：弹层族 + 状态族收尾

- 基线：`docs/design/polish-sheets/`（详情面板宽/窄 + 模态、持仓表单、导入、AI 解读模板态、更新面板、关闭拾穗、深/浅）
- 结论：弹层族基线整体达标（sheet 2px 圆角、焦点环、ARIA、空态、深/浅一致）；发现并修复 1 处 1.3.12 设置迁移的文案遗留——「关闭拾穗」弹层「可随时在『设置 → 关于』里修改」→ 「设置 → 启动与托盘」（grep 复核其余引用：README 的「设置 → 关于 → 检查更新」仍准确，保留）。
- 状态族（加载页/行情失败页/空态）：markup 使用既有 almanac 类（rs-card/spinner/market-banner/ov-empty），本轮无改动，随基线静态核对。
- 发布：Shisui-Setup-1.3.12.1.exe 24,841,551B SHA256 `6eb43997…`（installer=1.3.12.1 / payload=1.3.12.0，7z 内嵌一致）→ latest.json = **1.3.12.1**；提交 `8280983`。
- 对比图：`polish-sheets/compare-close-choice.png`。
- **说明：逐页界面美化程序（总览→持仓→研判→设置→弹层族→状态族）至此六站全部完成。**

## 追加（1.3.12.2）：每日研判迁入 AI 工作台 + 全功能扫描

- 每日研判成为 AI 工作台第三标签（模型与套餐 / AI 解读 / 每日研判），复用 renderReportPanel；设置收编为 5 分区（外观 / 启动与托盘 / 快捷键与帮助 / 数据与缓存 / 关于）。提交 `e2d8885`。
- 发布：Shisui-Setup-1.3.12.2.exe 24,840,566B SHA256 `50033170…`（installer=1.3.12.2 / payload=1.3.12.0，7z 内嵌一致）→ latest.json = **1.3.12.2**。
- **全功能扫描（隔离 APPDATA + CDP，21 项）**：四页渲染；AI 三标签（每日研判面板按钮/状态齐全）；设置 5 分区；主题三选 + 跟随系统（localStorage=system，实际应用 dark）；持仓新增（UI+磁盘）与删除（UI+磁盘同步移除 510050，confirm 自动接受后完成）；导入解析真实 IPC（中文表头 CSV → 510050/159949 两行）；纪律按钮 4 项；研究子标签 5 项；AI 解读模板 + 未配置入口；更新检查读真实签名清单 →「已是最新版本 v1.3.12.2」；复制诊断（剪贴板不可用 → 降级文本 + pre）；**立即生成报告**（真实网络强刷 → report_20261123.md 落盘、状态「最近运行成功/历史报告 1 份」）。
- 未执行（刻意为避免动真实系统）：目录打开按钮（会弹 Explorer 到用户桌面）、计划任务开关（schtasks 属真实注册表/任务计划）、清空缓存（破坏性）。
- 扫描证据：`docs/design/functional-sweep-1.3.12.2/`（results.json、各步截图、compare-ai-report-tab.png）。

## 追加（1.3.12.3）：AI 信息架构回归 + 每日研判布局重排

- 决策：用户指令「套餐与模型加入到设置中，AI研读和每日研判分别换个位置」→ 选定「解读→研判页；报告→设置页」；撤销 1.3.12 引入的 AI 工作台顶级页，侧栏恢复 总览 / 持仓 / 研判 / 设置 四项。
- 结构：设置 7 分区（外观 / 启动与托盘 / 快捷键与帮助 / AI 模型与套餐 / 每日研判 / 数据与缓存 / 关于）；AI 解读为研判页底部常驻卡（默认模型 + 外发范围两条 + 打开解读 / AI 模型与套餐）；解读弹层「检查 AI 设置」跳 设置 → AI 模型与套餐；快捷键帮助文案同步。
- 每日研判重排（回应「布局完全不合理」）：状态带（chip 已开启·工作日 16:10 / 未开启 · 最近运行 · 历史报告 N 份 · 右对齐任务开关）→ 最近报告行（日期 · 文件名，完整路径只在 title，右「打开」）→ 操作行（立即生成 / 打开报告文件夹）；删除裸路径与「也可以在数据与缓存打开」重复提示。
- 验证（隔离 APPDATA + CDP 1440×900，深浅各一轮；`results.json`）：导航 4 项、无 #tab-ai；设置 7 分区；AI 面板 URL/模型/获取/Key/保存/测试 + 4 张额度卡；研判页 AI 卡（未配置时「解读走模板兜底」）与两个入口；解读弹层 → 设置跳转落点正确；报告带 chip/最近运行/历史数/toggle、最近报告行文件名 + title 全路径、无裸路径、无重复提示；更新面板读真实签名清单 →「已是最新版本 当前 v1.3.12.3」（Ed25519 已验证 · SHA-256 已比对）。
- 环境备注：从仓库路径启动的 exe 在代理沙箱内无法读取 schtasks（任务状态显示未开启）；截图使用同字节临时副本启动（与真实安装一致，显示已开启）。Rust 侧本轮未改。
- 发布：Shisui-Setup-1.3.12.3.exe 24,840,449B SHA256 `73aa7985…`（installer=1.3.12.3 / payload=1.3.12.0，7z 内嵌一致）→ latest.json = **1.3.12.3**；提交 `3aa1947`。
- 对比图：`docs/design/restructure-1.3.12.3/compare-{report,ai-models,ai-review}-{dark,light}.png`。

## 追加（1.3.12.4）：模型设置更名 + 可搜索模型选择器 + AI 接口 SSRF 防护

- 更名：设置分区「AI 模型与套餐」→「模型设置」（侧栏、标题、面包屑、研判页入口、解读弹层文案同步；内部 id 仍为 ai）。
- 模型字段重做（参考 CC Switch 的 ModelDropdown/ModelInputWithFetch）：输入框右侧箭头打开自绘列表，面板内含搜索框（过滤计数 `3/31`）、当前值高亮 + 勾选、刷新按钮；支持 ↑/↓/Enter/Esc 与点选填入；「获取模型」成功后自动打开列表；无缓存时箭头禁用。移除原生 datalist。
- 安全：新增 `core/ai_endpoint.rs`，`ai_request`（测试连接/解读/日报）与 `fetch_ai_models` 统一校验 Base URL——只允许公网 http/https，拒绝 localhost/环回/私有/保留地址与纯数字主机变体；7 组单测（Rust 209 passed）。本机/内网模型端点因此会被拒绝（如 ollama 127.0.0.1）；若后续需要本地端点，需另做显式白名单提案。
- 验证（隔离 APPDATA + CDP 1440×900，深浅各一轮；`results.json`）：分区名/标题/面包屑=模型设置；datalist 已移除；无缓存时箭头禁用、注入 31 个模型后启用；列表 31 行、计数 `31 个`、当前值 `deepseek-v4.1-flash` 选中；搜索 `claude` → 3/31；键盘过滤 `kimi` + ↓ + Enter → 输入框变为 `kimi-k2`、面板关闭、aiDirty=true；SSRF 实测 `http://127.0.0.1:11434/v1` → 「该地址指向本机或内网（SSRF 防护）」；研判页卡片入口文案=模型设置、点击落点为 设置 · 模型设置；更新面板读真实签名清单 →「已是最新版本 当前 v1.3.12.4」（Ed25519 已验证 · SHA-256 已比对）。
- 发布：Shisui-Setup-1.3.12.4.exe 24,843,090B SHA256 `5cd0e43a…`（installer=1.3.12.4 / payload=1.3.12.0，7z 内嵌一致）→ latest.json = **1.3.12.4**；提交 `8c34edd`。
- 对比图：`docs/design/model-settings-1.3.12.4/compare-picker-{dark,light}.png`。before 的浅色窗口截图保留了原生 datalist 只显示前缀匹配项的缺陷现场。
