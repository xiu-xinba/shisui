# Changelog

格式参考 [Keep a Changelog](https://keepachangelog.com/zh-CN/1.1.0/)，版本号遵循语义化版本的 patch 递增习惯：没有重大内容更新时只递增最后一位。

## [Unreleased]

## [1.5.7.20] - 2026-12-26

> 四段小步更新（不升三段号、不打 tag，直推本地签名更新源）：全软件深度审计与集中修复——消除 3 项 P0 级数据/MCP/进程死锁隐患，修复 13 项 P1 级凭据隔离、竞态、推理链泄露、路径规范化、安装发布链与 CI 漂移缺陷，并同步清理前端与文档漂移。

### Fixed

- **修复投顾上下文与独立 MCP 的 P0 数据失真（P0-1 / P0-2）**：
  - `advisor_context.rs` 输出宽基指数涨跌幅时将小数比例正确换算为百分点数（`pct * 100.0`），并在市场温度过期（`temperature_stale`）时输出 `null` 而非 `0.0` 哨兵；
  - `macro_feeds.rs` 在 `assemble_market` 末尾原子持久化精简 `cache/latest_market_snapshot.json`；`shisui-cli` 读取真实 `latest_market_snapshot.json` 与 `cache/kline_{sh|sz|bj}<code>_<len>_<YYYYMMDD>.json` 缓存，彻底修复外部 MCP 宿主拿不到行情快照与持仓现价的问题；
  - `shisui-cli` 同步支持 `ReportMeta` 模型/档位字段与 RFC3339 时间戳、历史补录防覆盖 `latest.md`、SQLite `busy_timeout(5s)`、受限 stdin 读取（2 MiB）、安全原子写（绝不先删目标文件）、大小写无关 `Content-Length` 与全量 JSON-RPC 通知忽略。
- **消除子进程取消/超时管道死锁（P0-3）**：将 `JobObjectGuard` 传入 `wait_child_with_streaming` / `wait_child_with_cancel` 与 `probe_binary_version`，取消或超时时先销毁 Job Object 终止整个子进程树再 `join` 管道线程；绑定 Job Object 失败时立即清理已拉起子进程。
- **修复后端核心边界与安全细节**：
  - `research_cmd.rs` `ai_report` 改用 `raw.get(start..=end)?`，杜绝 `}` 先于 `{` 时的切片 panic；
  - `serve.rs` `has_external_pack_dir` 跳过 `null` 字段，封堵 `{"pack_dir": null, "packDir": "..."}` 绕过；
  - `research.rs` `normalize_financial` 豁免 `roe`/`eps`/`dividend_per_share`/`total_shares`/`*_ratio`/`*_margin` 等非货币比率与每股指标并同步将 `unit` 更新为 `"元"`；
  - `etl.rs` 多标的 watermark 改取最小值（`.min()`）并透传 `opts.force`；
  - `quota.rs` Copilot `unlimited=true` 窗口固定满额，避免上游返回 `percent_remaining: 0` 误报「已用完」；
  - `report.rs` 与 `shisui-cli` 将元数据 JSON 中的 `-->` 转义为合法 JSON `--\u003e`。
- **加固 OpenCode / 投顾运行时与定时研报**：
  - 分离 `apply_opencode_credential_env`，不再向 OpenCode 注入 `OPENAI_API_KEY`/`OPENAI_BASE_URL` 污染原生提供方，且支持在 `engine_native` 模式下按需选择 `shisui/*`；OMP/自定义 CLI 凭据注入前置 `validate_ai_target` SSRF/HTTPS 校验；
  - `ensure_opencode_server` 增加启动互斥锁并按官方 `waitForPlugins` 等待 `/api/plugin` 就绪，支持 IPv6 `[::1]` 环回、语义版本号排序、`opencode-cli.exe` 自动探测及本机桌面后台服务状态识别；
  - 剥离 Windows `\\?\` verbatim 路径前缀（修复 `--serve` 下插件 `file://` URI 与 `x-opencode-directory`）；
  - `extract_text_from_cli_output` 严格过滤 `reasoning` / `tool_use` 等非正文事件，防止思考链泄入研报；
  - 显式选择「模型默认」思考强度时不再复活旧 SQLite `reasoning_effort`；`redact_secrets` 全量脱敏所有 `Bearer`/`Basic` 令牌；
  - `cli.rs` 定时研报复用 `build_system_instructions_at`（热加载 `agent/skills/*.md` 并剥离 YAML frontmatter）、补齐 `tech_views` 并排除当日避免自引用；`open_folder("agent")` 改为播种并打开用户可写 `%APPDATA%\ashare-quant\agent`；`plugins/shisui-advisor/plugin.js` 补齐 `shisui_get_full_context` 工具。
- **补齐安装发布链、CI、前端与文档一致性**：
  - `setup.nsi` 在安装/升级与卸载前检测并关闭正在运行的 `shisui-cli.exe`；`build_release.ps1` 与 `publish_update.ps1` 补齐 `agent/` 资产与 `shisui-cli.exe`（manifest/payload/归档内嵌）全链路 SHA-256 校验；
  - `.github/workflows/ci.yml` 与 `scripts/test.ps1` 完全对齐（补齐 3 个语法检查、3 套前端测试与 `test_serve_web.ps1 -TestDesktopConflict`）；
  - 修复前端 `loadOpenCodeModels` 在未安装 CLI 时跳过已运行 OpenCode Desktop 后台服务的问题、修正 `.cc-app-switcher` 3 列网格、清理 ~320 行废弃 `#tab-advisor` 样式与死演示代码，并同步更新 `DESIGN.md`、`UX-CONTRACT.md`、`README.md`、`shisui-agent/README.md`、`shisui-agent/skills/daily-report/SKILL.md` 与 `docs/AGENT_MEMORY.md`。

## [1.5.7.19] - 2026-12-26

> 四段小步更新（不升三段号、不打 tag，直推本地签名更新源）：按 OpenCode 官方开源仓库（`anomalyco/opencode`）契约彻底修复模型拉取竞态与付费/免费分组错误——优先发现并复用本机运行中的 OpenCode 后台服务（`service.json`），严格等待 `/api/plugin` 就绪（`waitForPlugins`）后再联合读取 `/api/provider` 与 `/api/model`，按 `cost` 真实区分 `OpenCode Go`、`OpenCode API`（付费）、第三方提供方与 `OpenCode 免费模型`。

### Fixed

- **修复冷启动竞态导致的 96 条未过滤原始缓存误读**：对齐 OpenCode 官方 `packages/cli/src/services/plugin-startup.ts`（`waitForPlugins`），读取模型前强制等待 `GET /api/plugin` 返回非空插件列表后再查询 `/api/provider` 与 `/api/model`，彻底消除启动前 1–2 秒缺失 `opencode-go` 且混入未授权模型的问题。
- **优先对接本机已运行的 OpenCode 桌面端/CLI 后台服务**：按官方 `packages/client/src/service-probe.ts` 契约读取 `~/.local/state/opencode/service.json`（严格锁定环回 `127.0.0.1`/`localhost`），实时同步与本机 OpenCode 完全一致的已登录模型与提供方；同时在未安装受管 CLI 时自动识别 OpenCode 桌面端自带 `opencode-cli.exe`。
- **修复 `OpenCode Go`、`OpenCode API` 与免费模型的分类口径**：对齐官方 `isFreeModel` 与 `split_free_models` 逻辑，依据 `/api/provider` 真实提供方名称与 `/api/model` 的 `cost`（兼容对象与分层数组）严格拆分 `OpenCode Go`、`OpenCode API`（付费）、其他已连接提供方、拾穗接口档案与 `OpenCode 免费模型`，过滤 `deprecated` 与非对话模型，并展示每个模型的官方 `defaultVariant` 推荐思考强度。

## [1.5.7.18] - 2026-12-26

> 四段小步更新（不升三段号、不打 tag，直推本地签名更新源）：统一 OpenCode 工作区为 `shisui-advisor` 并按北京时间精确到分钟命名可见会话；升级五项深度研报提示词与盲区硬结构；在「每日研判」生成前支持直接从 OpenCode 导入并选择模型与思考强度档位（`provider/model#variant`）。

### Added

- **从 OpenCode 直接导入模型与思考强度档位**：新增 `list_opencode_models` 命令，通过本地常驻 OpenCode v2 `/api/model`（兜底 `opencode models --standalone`）自动导入已登录模型（如 `opencode-go/*`、`opencode/*` 与拾穗档案）及每个模型真实支持的思考强度 `variants`（如 `minimal / low / medium / high / xhigh / max`）；在「每日研判」顶部工具条新增「模型」「导入模型」「思考强度」联动选择器并记住上次偏好，生成时按 `-m provider/model#variant` 透传并记录在研报元信息条中。

### Changed

- **统一 OpenCode 工作区与分钟级可见会话命名**：常驻 `opencode serve` 与 `--standalone` 回退统一落在 `%APPDATA%\ashare-quant\shisui-advisor` 工作区，移除 `--archived` 隐藏参数，并通过 `--title` 按北京时间精确到分钟命名（`YYYY-MM-DD HH:MM 每日研报 · <风格>`），在 OpenCode 桌面端整齐归拢且可直接点开继续追问。
- **五项深度研报提示词升级**：更新 `shisui-agent/skills/{daily-report,blindspot-audit,advisor-chat}/SKILL.md` 与 `plugins/shisui-advisor/prompts/*.md`，强制开篇「今日一页结论」（含行动级别三选一）、投资者画像与 `notes` 硬分流、跨日「相对上期的边际变化」复盘、盲区三段式硬结构（`持仓/指标锚定 → 为何忽略 → 证伪/兑现信号`）及无头模式联网缺失的一句话收口，同时将提示词裁剪上限提升至 4,200 字符。

## [1.5.7.17] - 2026-12-26

> 四段小步更新（不升三段号、不打 tag，直推本地签名更新源）：修复 OpenCode v2.6.7 无头模式下调用内置 `websearch` 触发交互确认导致以 `Cancelled a request for input this run cannot answer: Web Search` 中止的问题。

### Fixed

- **禁用 OpenCode 无头交互式内置 `websearch`**：`shisui_profile` 无头沙箱下将 OpenCode 内置 `websearch` 显式设为 `deny`（保留 `webfetch` 与 `shisui-cli MCP`），避免 OpenCode 弹出无头无法应答的「Web Search」确认请求并强行以 exit 1 丢弃已生成的研报。
- **已完成正文优雅保留**：若外部 CLI 在完整输出研报正文后仍因跳过交互式工具返回非零退出码，`run_opencode_turn` 保留已完成正文并标注降级说明，不再白白丢弃已生成内容。

## [1.5.7.16] - 2026-12-26

> 四段小步更新（不升三段号、不打 tag，直推本地签名更新源）：优化 OpenCode 深度研报执行轮次与耗时——完整内嵌本地上下文免重复工具调用、新增批量 MCP 工具 `shisui_get_full_context`、沙箱禁掉无关的 `subagent/glob/grep` 并增加实时轮次/思考 token 进度反馈与 360 秒安全上限。

### Changed

- **消除推理模型多轮无效工具调用**：`build_cli_arg_prompt` 将内嵌上下文上限提升至 14,000 字符并在完整内嵌时显式指示模型直接复用、不再逐个串行调用 `shisui_get_*`；`shisui-agent/skills/daily-report/SKILL.md` 将联网检索收口为最多 1–2 次并行 `websearch`；`shisui-cli mcp` 新增 `shisui_get_full_context` 单次批量工具；OpenCode 沙箱额外禁用 `subagent` / `glob` / `grep` 防止绕路耗时。
- **实时轮次与思考 token 反馈**：`emit_opencode_live_line` 同步解析 `step_start` / `step_finish` 推送当前推理轮次与思考 token 数，每日研报安全超时上限放宽至 360 秒。

## [1.5.7.15] - 2026-12-26

> 四段小步更新（不升三段号、不打 tag，直推本地签名更新源）：修复仅开启 Windows 系统代理（如 Clash `127.0.0.1:7897`）而未设置全局 `HTTP_PROXY`/`HTTPS_PROXY` 环境变量时 OpenCode 无法走代理导致 180 秒超时（并二次重试 360 秒）的问题，同时增加 OpenCode 实时流式进展推送与超时诊断输出。

### Fixed

- **自动继承 Windows 系统代理**：通过原生 Win32 注册表 API（零 PowerShell、零额外依赖）读取 `HKCU\...\Internet Settings`（`ProxyEnable` / `ProxyServer`），在未显式设置代理环境变量时自动为 OpenCode / OMP / 自定义 CLI 与 GitHub Release 下载注入 `HTTP_PROXY` / `HTTPS_PROXY`，同时强制 `NO_PROXY=127.0.0.1,localhost` 防止本机常驻服务环回被代理劫持。
- **消除 360 秒双重超时与交互卡死**：`run_opencode_turn` 在常驻服务超时后立即返回错误不再回退二轮全额超时重试；沙箱权限显式禁用 `question: deny` 防止无头研报生成等待人工问答；每日研报超时上限提升至 240 秒。
- **实时流式阶段/正文推送与超时诊断**：`wait_child_with_streaming` 逐行读取 OpenCode JSONL 输出并实时向界面推送推理、工具调用与正文增量，若仍发生超时则附带最后一条可读输出或连通性提示。

## [1.5.7.14] - 2026-12-26

> 四段小步更新（不升三段号、不打 tag，直推本地签名更新源）：修复 OpenCode 执行每日研报时因 `SKILL.md` 开头 YAML frontmatter `---` 被 CLI 参数解析器误判为 `Unrecognized flag: ---` 的问题。

### Fixed

- **剥离技能 YAML Frontmatter 与位置参数防 `-` 守卫**：`advisor_session::build_system_instructions` 与 `shisui-cli` `prompts/get` 在拼装提示词前自动剥离 `SKILL.md` 顶部 `--- ... ---` 元数据块；同时在 `advisor_runtime::build_cli_arg_prompt` 增加防连字符开头守卫，确保传给外部 CLI 的位置参数绝不会被误解析为命令行 flag。

## [1.5.7.13] - 2026-12-26

> 四段小步更新（不升三段号、不打 tag，直推本地签名更新源）：落地参考 Open Design 的「薄桌面工作台 + 独立 Agent 能力层 + CLI/桌面双向调用」架构——单安装包随附原生 `shisui-cli.exe`（标准 stdio MCP Server）与热可编辑的独立 `agent/` 技能包，桌面端默认委托 OpenCode + `shisui-cli mcp`，同时移除内置聊天工作台与 `builtin_api` 通道。

### Added

- **原生 `shisui-cli.exe`（CLI + 标准 stdio MCP Server）**：随拾穗桌面安装包同目录部署（零 Node/Python 依赖），提供 `mcp`（7 项只读工具 + 1 项保留客观底账锚点的受控研报回写工具 + 3 项标准 Prompt）、`export-context`、`import-report` 与 `mcp-config`，让 OpenCode / Claude Code / Codex / DSH 等外部宿主与拾穗桌面端双向共享同一套脱敏账本与研报目录。
- **独立 `shisui-agent/` 技能资产包**：将每日深度研报、盲区审计、私人投顾对话规范与 4 套内置风格解耦为独立目录（安装到 `agent/`，并支持 `%APPDATA%\ashare-quant\agent\` 热覆盖，修改提示词与分析方法论无需重装桌面端）。
- **外部宿主双调用 MCP 接入卡片**：设置页「Agent 引擎与画像」新增 MCP 配置卡，一键切换并复制 OpenCode / Claude Code / 通用 MCP JSON 配置，支持一键打开独立技能目录；「每日研判」支持一键复制外部 Agent 追问上下文提示词。

### Changed

- **桌面端架构瘦身与 OpenCode MCP 联动**：移除侧边栏自建「私人投顾」聊天室页面与 `builtin_api`（通道 1），桌面端专注数据底座、可视化与研报阅读；OpenCode 沙箱运行时自动开启自定义模型 `tool_call: true` 并原生挂载 `shisui-cli.exe mcp --readonly`。

## [1.5.7.12] - 2026-12-26

> 四段小步更新（不升三段号、不打 tag，直推本地签名更新源）：修复 OpenCode v2.6.7 执行投顾/每日研判时未注入拾穗 AI 接口档案导致误用免费模型配额报错（`provider.free-limit` 429），修复 JSONL 错误在 `step_start` 处被截断的问题，并升级常驻服务对接至 OpenCode v2 原生鉴权协议。

### Fixed

- **OpenCode 同步拾穗 AI 档案与模型路由**：`build_opencode_runtime_config` 在 `shisui_profile` 模式下将当前激活的拾穗 AI 接口档案映射为 `provider.shisui`（`@ai-sdk/openai-compatible`，API Key 仅通过 `{env:SHISUI_PROVIDER_API_KEY}` 引用，绝不将明文密钥写入配置）并显式传入 `-m shisui/<model>`，彻底解决 OpenCode 误走内置免费模型触发 `Free usage limit reached (429)` 的问题；若尚未配置接口档案则提前给出明确中文引导。
- **OpenCode v2 常驻服务鉴权与沙箱隔离**：`ensure_opencode_server` 为本地 `opencode serve` 生成每次启动独立的随机密码（`OPENCODE_PASSWORD` / `OPENCODE_SERVER_PASSWORD`），并通过 `opencode run --server`（失败自动回退 `--standalone`）加 `NO_PROXY=127.0.0.1,localhost` 与 `--archived --auto` 连接，避免旧版 HTTP `/session` 405 与全局后台服务串用。
- **CLI JSONL 错误提取防截断**：新增 `extract_error_from_cli_output`，精准提取 OpenCode / OMP JSONL 中 `type == "error"` 的状态码、错误类型与完整信息，不再被前序 `step_start` 行占满 300 字符而截断；且当 stdout 仅含 JSONL 事件而无正文时，绝不再把原始 JSONL 误当正文输出。

## [1.5.7.11] - 2026-12-26

> 四段小步更新（不升三段号、不打 tag，直推本地签名更新源）：为投顾 CLI 一键校验安装增加实时可视化下载安装进度卡（五步阶段条 + 实时进度条 + 百分比 + 已下载/总大小 + 下载速度）。

### Added

- **投顾 CLI 实时流式下载与五步进度卡**：Rust 后端 `install_engine_online` 升级为 64KB 分块流式下载并节流上报 `percent`、`downloaded_bytes`、`total_bytes`、`speed_bps` 与 5 个安装阶段事件（查询官方发布 / 获取校验清单 / 下载安装包 / 校验并解压 / 自检与落盘）；前端在「设置 → 投顾引擎与画像」渲染五步可视化进度卡片（含实时百分比、填充进度条与表格体 MB/速度读数），点击即刻出现，切换安装不同引擎不串号。

## [1.5.7.10] - 2026-12-26

> 四段小步更新（不升三段号、不打 tag，直推本地签名更新源）：修复投顾 CLI 一键校验安装触发 GitHub API 匿名限流 HTTP 403，并将大包下载改为分段读超时、提升包体上限至 512MB。

### Fixed

- **绕过 `api.github.com` 匿名限流（HTTP 403）**：`fetch_latest_github_release` 优先通过 `github.com/{repo}/releases/latest` 302 重定向 + `expanded_assets/{tag}` 解析官方附件与 `SHA256SUMS`（`api.github.com` 降为兜底），彻底避免共享代理出口 IP 耗尽每小时 60 次匿名 API 配额导致安装失败；错误信息补充精确主机名与限流提示，并支持环境变量代理。
- **大体积 CLI 安装包兼容性**：将官方安装包下载与解压体积上限由 256MB 提升至 512MB（兼容约 371MB 的 OMP Windows x64 安装包），并将下载超时由整请求 120s 改为连接 20s / 单次读 60s，避免慢速代理下大文件传输中途误判超时。

## [1.5.7.9] - 2026-12-26

> 四段小步更新（不升三段号、不打 tag，直推本地签名更新源）：修复桌面端全部 12 个投顾 Tauri IPC 参数名 `snake_case` 缺失报错、修复超宽屏全屏下投顾设置子页签居中错位，并将「私人投顾」拆分为侧边栏独立工作台、恢复「每日研判」为全宽 AI 研报阅读工作台。

### Fixed

- **桌面端投顾 Tauri IPC 参数契约修复**：为 `main.rs` 中 `install_advisor_engine`、`import_advisor_engine_local`、`uninstall_advisor_engine` 与 `commands.rs` 中 9 个多词参数投顾命令（新增 `wrapper_snake!` 宏）统一声明 `#[tauri::command(rename_all = "snake_case")]`，彻底修复点击「一键校验安装」等操作报 `missing required key engineId` 的桌面 IPC 参数不匹配错误，并在 `tests/contract-sync.test.js` 新增静态回归门禁。
- **超宽屏全屏设置子页签错位修复**：将 `.cc-subtabs` 的简写 `margin: 0 0 18px` 改为 `margin-top: 0; margin-bottom: 18px`，不再覆盖 `.settings-panel > * { margin-inline: auto }`，修复 `2560×1440` 等超宽屏全屏下子页签贴左、标题与卡片居中错位的问题；修复点击引擎药丸跳转设置页时参数传字符串未落到「投顾引擎与画像」分区的问题。

### Changed

- **「私人投顾」独立工作台与「每日研判」净化**：在左侧工作台导航新增独立顶级入口 **「私人投顾」**（`#tab-advisor`，采用类 VS Code Agent 的左侧 276px 会话轨 + 右侧全高居中对话主区与固定底部输入框，≤980px 自动收口为顶部会话条）；**「每日研判」**（`#tab-report`）移除右侧追问栏，回归纯净全宽的 AI 研报生成与阅读工作台，并在阅读器工具栏提供「前往私人投顾追问」快捷跳转（自动携带当前研报日期作为上下文）。

## [1.5.7.8] - 2026-12-25

> 四段小步更新（不升三段号、不打 tag，直推本地签名更新源）：落地全界面排版深度审查修复（5 项 P1 + 7 项 P2），补齐海外观察/沪深300/上证50 证据表格与列表排版、修复侧栏折叠 ECharts 错位与每日研判追问卡视口溢出。

### Fixed

- **每日研判右侧投顾追问卡与快捷芯片**：为 ≥1280px 下的 `.advisor-chat-card` 增加 `max-height: calc(100dvh - 150px)` 与消息区弹性滚动，防止多轮对话将输入区与发送按钮推出屏外；快捷追问芯片圆角统一为 `2px` 印章，统一会话栏按钮权重与 `1279.98px` 断点。
- **侧栏折叠 ECharts 尺寸联动**：`applyRailState()` 折叠/展开 216px↔56px 侧栏时自动触发 `resizeCharts()`（含 `210ms` 过渡完成补算），消除 ±160px 画布空白或溢出。
- **研判只读证据卡与首屏预算**：为「海外观察」「沪深300研究」「上证50研究」补齐原生数据表单元格内边距/行线/右对齐 `.num`、宋体 `> h3` 与列表缩进；将 `980×640` 下 `.research-tabs` 顶边收口回 `327px`（满足 `≤330px` 预算）。
- **投顾设置工作区与全站细节**：隐藏空进度/状态槽消除 AppSwitcher 与主舞台间 ~54px 空洞；`custom_cli` 无按钮时不渲染空条带；补齐全局 `.chip-ok/.chip-warn/.chip-info/.chip-muted` 印章样式；修复总览 `.ov-focus-list` `+8px` 溢出、`681px` `dd.ledger-note` 溢出、数据与本地库 2 列底线错落及 `≤860px` 横向设置栏激活底线。
- **契约文档与审计报告**：同步修正 `DESIGN.md` 与 `UX-CONTRACT.md` 漂移条款，新增 `docs/acceptance/shisui/ui-layout-audit-2026-12-25/report.md` 及前后对比截图。

## [1.5.7.7] - 2026-12-25

> 四段小步更新（不升三段号、不打 tag，直推本地签名更新源）：参考 CC Switch 交互结构重构「设置 → 投顾引擎与画像」布局，消除嵌套引擎大卡片与长页纵向堆叠。

### Changed

- **「设置 → 投顾引擎与画像」CC Switch 风格工作区重构**：新增顶部三段工作区页签（`CLI 引擎` / `投资者画像与隐私` / `顾问风格库`，支持方向键与 Home/End 导航）；`CLI 引擎` 采用水平 AppSwitcher 引擎切换栏 + 单一聚焦引擎详情舞台（零嵌套卡片，含水平生命周期操作条与细线分隔配置行）；`投资者画像与隐私` 改为 2 列满宽表单 + 细线开关列表；`顾问风格库` 改为左侧风格列表 + 右侧预览/就地编辑 Master-Detail 双栏，并在 ≤1100px / ≤720px 下自适应回流。
- **契约与设计文档同步**：同步更新 `UX-CONTRACT.md` 与 `DESIGN.md` 中的投顾设置工作区组件与响应式断点说明。

## [1.5.7.6] - 2026-12-25

> 四段小步更新（不升三段号、不打 tag，直推本地签名更新源）：落地拾穗私人投顾与多 CLI Agent 接入（M1），新增 CC Switch 式多引擎管理、独立只读插件 `shisui-advisor`、4 套顾问风格库及每日研判双核工作台。

### Added

- **多 CLI 投顾引擎管理（设置 →「投顾引擎与画像」）**：默认推荐 **OpenCode**（强制只读沙箱 `bash/edit/write=deny` + 独立插件 + Win32 Job Object 托管），同时支持 **OMP (`oh-my-pi`)**、**自定义 CLI（内置 DSH 无头预设）** 及零安装 **内置 AI 接口** 兜底；桌面端支持官方 GitHub Releases HTTPS 白名单 + 官方 SHA-256 校验 + Zip Slip 防护的一键安装/升级，以及离线本地 `.zip`/`.exe` 导入与卸载。
- **独立可复用插件 `plugins/shisui-advisor/` 与 4 套内置风格库**：内置「李大霄书籍稳健价值风（默认）」「新手白话启蒙风」「均衡防守与配置风」「宏观政策与景气追踪风」及自定义 Markdown 风格库，强制附带「你可能没注意到的风险与反方视角」与合规免责声明；既有本地规则明确标注 `advisory_only`。
- **每日研判双核工作台**：宽屏（≥1280px）左侧 62% 研报阅读（通过 `<!-- shisui-facts-anchor -->` 锚点在「深度研报 / 纯底账 / 原始 Markdown」间无损切换）+ 右侧 38% 持久化多轮私人投顾追问（周末/无研报时亦可随时开聊），窄屏（<1280px）切换为顶部双页签；新增受 token/Host/Origin 鉴权的 `GET /api/advisor-stream` SSE 与 Tauri `advisor-stream` 流式通道。
- **SQLite Schema v4 与默认隐私脱敏**：自动备份 `shisui.db.pre-v4.bak` 后幂等迁移新增 `advisor_config` / `advisor_sessions` / `advisor_messages`；默认仅向 AI 传递持仓比例与盈亏百分比，绝不外发持仓份额与具体金额（用户可在设置中显式开启）；`--serve-web` 硬拦截桌面专有安装命令与 `save_advisor_config` 敏感路径/模板/风险确认注入。

## [1.5.7.5] - 2026-12-25

> 四段小步更新（不升三段号、不打 tag，直推本地签名更新源）：修复桌面单写者锁前置时机与网页版多标签 HTTP/1.1 连接池耗尽风险，并重设全局四角色字体体系。

### Fixed

- **桌面版数据目录单写者锁前置**：将 `.serve.lock` 获取改由独立 Tauri 插件在 `tauri_plugin_single_instance` 之后、窗口/WebView2 与 `.setup()` 之前执行，避免 `--serve-web` 运行期间启动桌面版提前触发 DB 播种、预览清理、建窗闪现或托盘残留；`scripts/test_serve_web.ps1 -TestDesktopConflict` 新增 `.setup()` 隔离探针断言并在退出后自动清理临时测试目录。
- **网页版多标签 presence 连接池防耗尽**：`src/serve-presence.js` 启动时立即提取字符串 token 副本，并通过 Web Locks（`ifAvailable` 探测 + leader 接管）协调同浏览器配置多标签稳态共享 1 条 SSE presence 流，防止 6+ 标签页占满 HTTP/1.1 同源并发连接槽导致 `/api/invoke` 卡死；新增 2 项 Node 回归测试。
- **文档与报告整理**：同步 `DESIGN.md` 的字体体系、侧栏日期、设置导航宽度及研判 5 页签描述；对 1.5.7.2/1.5.7.3/serve-web 验收报告中的本机路径做脱敏。

### Changed

- **全局四角色字体体系重设**：重构 `src/styles.css`、`src/layout.css`、`src/research.css`、`src/quota.css` 与 `src/app.js` ECharts 令牌——标题与标的衬线（`--serif`）优先启用思源宋体可变字体（`Source Han Serif SC` / `Noto Serif SC`，淘汰点阵 `SimSun` 与伪粗体 `STSong`）并采用中文正微字距；正文界面（`--sans`）优先思源黑体可变字体（`Noto Sans SC`）与 `Segoe UI Variable Text` 统一字重过渡并按深/浅主题微调光晕字距与光学字重；金融数值（`--num`）统一使用表格体等宽数字；代码/路径/日志收敛至 `--mono`。

## [1.5.7.4] - 2026-12-25

> 四段小步修复（不升三段号、不打 tag，直推本地签名更新源）：侧栏日期统一字体，展开改为常规「年月日 周几」行，折叠态移除 19px 大号日号。

### Changed

- **侧栏日期排版统一**：展开侧栏时 `2026年12月24日 周四` 一行显示，年/月/日/周统一使用 `--sans` 字体、`12px`、字重 `500`、颜色 `--label-2`，年月日按顺序连写，周几只保留 `6px` 间距；折叠态改为 `12月24日` / `周四` 两行小字，移除 19px 大号日号。`setSideDate()` 同步输出带「年/月/日」后缀的日期，无效日期回退为「行情日期 / 未获取」。

## [1.5.7.3] - 2026-12-25

> 四段小步修复（不升三段号、不打 tag，直推本地签名更新源）：修复真实浏览器中网页版 presence 脚本晚于 bridge.js 执行、读不到 token 而不连接/不自动退出的问题。

### Fixed

- **真实浏览器网页版自动退出修复**：`--serve-web` 注入的 `/serve-presence.js` 改为在 `<head>` 中同步执行（去除 `defer`），在页面底部 `bridge.js` 读取并移除 token `<meta>` 之前捕获 token 并建立 `/api/serve-presence` SSE 连接；修复此前真实浏览器不注册 presence、关闭最后页面后服务残留并导致下次启动误报「桌面版拾穗正在运行」的问题。
- **回归覆盖**：Rust 资源服务测试断言 presence 脚本不带 `defer` 且位于 `bridge.js` 之前；新增 `scripts/test_serve_web_edge.js` 使用隔离数据目录与 headless Microsoft Edge 实测页面加载、无 token meta 残留、关闭浏览器后 5s 内 exit 0。

## [1.5.7.2] - 2026-12-24

> 四段小步更新（不升三段号、不打 tag，直推本地签名更新源）：新增真正可由桌面快捷方式启动的本机网页版入口 `--serve-web`，并接入共享数据目录锁、内嵌前端资源与 presence 自动退出。

### Added

- **本机网页版启动入口 `--serve-web`**：固定使用真实用户数据目录 `%APPDATA%\ashare-quant`，可直接由桌面快捷方式启动；默认随机端口仅绑定 `127.0.0.1`，通过默认浏览器打开 `http://127.0.0.1:<port>/`（token 不进入 URL，不弹出控制台）；前端资源由 Tauri `generate_context!()` 内嵌到 exe，不再依赖仓库/安装目录旁的 `src/`。
- **桌面版 ↔ 网页版跨进程单写者锁**：桌面壳与 `--serve-web` 共用数据目录 `.serve.lock`（桌面壳在单实例检查后、WebView2 创建前获取并全程持有）；网页版被桌面版占用时原生提示并退出 1，桌面版被网页版占用时原生提示并退出 2；普通 `--serve --data-dir <隔离目录>` 的隔离语义与既有行为不变。
- **网页版 presence 自动退出**：仅网页模式注入 presence meta 与 `src/serve-presence.js`，页面通过带 token 的 `GET /api/serve-presence` SSE 流登记活跃标签（500ms 服务端心跳）；最后一个标签页断开后经 2.5s 重连宽限自动关闭服务、释放锁并以 0 退出；支持多标签、刷新/重连不误退、崩溃/RST 无 pagehide 退出；不使用 `setInterval`/后台页面定时器。
- **测试与验收支撑**：新增 Rust 单测（模式/参数/锁互斥/presence 状态机/内嵌资源与安全边界）、Node 测试 `tests/serve-presence.test.js`（presence 页面生命周期）、真实进程脚本 `scripts/test_serve_web.ps1`（隔离 `%APPDATA%`；多连接、宽限重连、锁冲突退出码、RST 断开、退出后重启）并接入 `scripts/test.ps1 -Smoke`。

## [1.5.7.1] - 2026-12-23

> 四段小步修订（不升三段号、不打 tag，直推本地签名更新源）：设置页改为全屏独立展示并移除设置导航图标。

### Changed

- **设置页全屏展示**：进入设置时隐藏左侧主导航栏（`#sidebar`），避免双侧栏并排拥挤，强化顶部「返回工作台」按钮可见性；
- **设置导航去图标**：移除设置侧栏六项的图标占位，保留清爽纯文字标题与单行功能简述。

## [1.5.7] - 2026-12-23

> 本次为 1.5.x 小版本（patch 更新）：重构设置页信息架构与侧栏导航，并整合 `1.5.6.1` 的软件内每日研判简报式排版升级一并发布至 GitHub Release 与本地签名更新源。

### Changed

- **设置页分类与导航重构**：
  - 将原先零散且含单条孤立组（含「关于 → 关于」重复命名）的四分组，重构为 **3 组 × 2 项**均衡结构（`LM.SETTINGS_NAV_GROUPS` 单一事实源）：
    - **偏好与行为**：外观与显示（主题、界面密度、动效）、启动与托盘（关闭行为、开机托盘）；
    - **服务与数据**：AI 模型与额度（接口档案、模型、额度）、数据与本地库（缓存、Pack、数据健康）；
    - **帮助与系统**：快捷键与术语（快捷键速查、指标术语表）、更新与关于（版本、签名更新、诊断）。
  - 为每个设置分区补齐专属 SVG 图标（含新增 `#i-book`）、单行功能简述、分组分隔线、「有更新」侧栏徽标提示与窄屏紧凑横排适配，同步对齐六个面板页头标题与分组标签。

### Fixed

- 修复「更新与关于」面板点击「打开数据目录」出错时错误状态引用未定义变量的问题。

## [1.5.6.1] - 2026-12-23

> 四段小步修订（不打 tag，直推本地签名更新源）：升级软件内每日研判报告排版与深浅色主题令牌一致性。

### Changed

- **每日研判软件内报告排版升级**：
  - 修复阅读器中未定义 CSS 变量导致的边框、分段按钮选中态与引用左栏缺失，全面对齐「市场通书」深浅色主题令牌；
  - 升级 `renderDailyReportMarkdown` 为编辑部简报排版：新增题头卡片（`.report-md-hero`）、多章节自动目录跳转条（`.report-md-toc`）、分节卡片（`.report-md-section`）、2 列市场快照键值网格（`.report-md-kv`）、多列表格数值右对齐/语义状态徽标/技术语气与盈亏红绿配色/原因码胶囊、以及嵌套二级列表支持。

## [1.5.6] - 2026-12-23

> 本次为 1.5.x 小版本（patch 更新）：将「每日研判」由纯外部文件模式升级为**软件内直接阅读历史报告 + 按需导出文件**体验（桌面端原生「另存为」对话框，`--serve` / 网页端浏览器下载 `.md`）。

### Added

- **每日研判软件内阅读器与按需导出**：
  - 后端新增 `list_daily_reports`、`read_daily_report`（严格校验 `YYYYMMDD` / `YYYY-MM-DD` 编号、拒绝符号链接/路径穿越、2 MiB 读取上限，`spawn_blocking` 非阻塞）及桌面端 `export_daily_report`（系统原生「另存为」对话框，原子写入且拒绝 UNC/设备路径与符号链接目标）；
  - 前端 `src/research-model.js` 新增纯函数安全 Markdown 渲染器 `renderDailyReportMarkdown`（先全量转义 HTML 再格式化标题/引用块/表格/列表/粗体/行内代码，杜绝 XSS）；
  - 「每日研判」页升级为软件内直接阅读体验：自动加载最新报告、支持下拉切换历史日期、切换「排版阅读 / 原始 Markdown」、一键「复制全文」，点击「立即生成」后自动在软件内打开新报告；仅在用户点击「导出文件…」（桌面端另存为 / 网页与 `--serve` 浏览器下载 `.md`）时才导出外部文件。

## [1.5.5] - 2026-12-22

> 本次为 1.5.x 小版本（patch 更新）：交付 **1.7.0 海外观察域**（前置实时 Spike、最小只读实现与 **NYSE Rule 7.2 美股交易日历 / EST-EDT 时钟 / 滞后守卫**），覆盖 U.S. Treasury 官方 par/real yield（10Y/2Y/2s10s/10Y TIPS）、CFETS 官方 USD/CNY 中间价、标普500（`100.SPX`）与纳斯达克100（`100.NDX100`）日线与 MA200、国内 QDII ETF（`513500` / `513100` / `159941`）同日同币种 CNY 折溢价核验，以及研判页独立「海外观察」只读子页签与演示适配。**不占用、也不宣称完成原 1.7.0 完整路线图**（S&P 500 / Nasdaq-100 官方指数估值未获许可前保持 `missing / OVERSEAS_INDEX_VALUATION_UNLICENSED`）。

### Added

- **1.7.0 海外观察域（前置 Spike + 最小只读版 + NYSE 交易日历，不占用 `1.7.0` 发布号）**：
  - 新增 `core::us_calendar`（`nyse_rule_7_2_builtin`）：覆盖 NYSE Rule 7.2 常规 10 个年度法定休市日（含周六元旦不向 12-31 调休特例、历史哀悼日与 13:00 ET 提前收盘日）及美国联邦夏令时（EST/EDT），计算美东目标交易日与跳休市滞后统计；
  - 新增独立海外域模块 `core::overseas`（Schema `shisui-overseas/1`）：接入 U.S. Department of the Treasury 官方 `daily_treasury_yield_curve`（10Y / 2Y / 2s10s）与 `daily_treasury_real_yield_curve`（10Y TIPS 与同日隐含盈亏平衡通胀）、CFETS 官方 `USD/CNY` 中间价（备源 `133.USDCNH` 显式标 `offshore_spot_fallback`）、标普500（`100.SPX`）与纳斯达克100（`100.NDX100`）日线与 MA200（接入 NYSE 交易日滞后守卫，滞后 ≥2 日标 `stale`），以及国内 QDII ETF（`513500` / `513100` / `159941`）同日同币种（`CNY`）折溢价核验（净值滞后诚实标 `stale / NAV_LAGS_CLOSE`）；
  - 坚守许可与独立域硬边界：不混入 A 股罗盘、不复用 A 股 PE / 股息 / 股债差；S&P 500 与 Nasdaq-100 官方估值未获许可前恒为 `missing`（`OVERSEAS_INDEX_VALUATION_UNLICENSED`）；显式输出标普500 / 纳指100 重叠提示（`overlap_warning`）与双时区标识（`America/New_York` / `Asia/Shanghai`）；
  - 补齐 `source_registry` / `pit` 登记、`commands::get_overseas_research`（`spawn_blocking`）、前端 `research-model.js::overseasResearchView`、`web-adapter.js::demoOverseasResearch` 及研判页「海外观察」只读子页签（遵守 T3 渲染边界与零交易指令守卫）。规格与验收见 [overseas-domain-1.7.0.md](docs/rules/overseas-domain-1.7.0.md) 与 [overseas-170-2026-12-22](docs/acceptance/shisui/overseas-170-2026-12-22/report.md)。

## [1.5.4] - 2026-12-21

> 本次为 1.5.x 小版本（patch 更新）：完成全面审查剩余 **7 项 P3 清零（47/47）**、持仓导入重复代码阻断（`B-17`）、新手术语表（`A-04`）、报告/快照 Pack 哈希透传（`A-16`）、罗盘决策日志复盘提醒（`A-06`）、2.0 研究 Spike 定稿（`A-02`）与 1.4.0 真实 6 指数样本外诊断收口（`A-03`，修复 `000016` CSIndex PE 预热与来源归属），并完成 1.6.0 数据层基础设施本机收口（`A-13` 多源 Reconcile 与冲突台账、`A-14` 完整数据健康页、`A-17` 交易日历驱动 opt-in 增量 ETL `--sync-incremental`、`A-20` 统一 PIT 契约与 18 数据集审计）。**不占用、也不宣称完成原 1.6.0 完整路线图**（历史 PIT 成分官方源、SZSE 份额与全市场广度仍保持 `[ ]`）。

### Added

- **术语表与新手解释（`PLAN.md` §8 候选 1）**：在 `src/layout-model.js` 新增只读纯数据 `GLOSSARY_ITEMS` 与 `filterGlossary`，覆盖 **PE 分位、ERP、MA200、折溢价、跟踪误差、风险预算** 六项核心指标（含定义、口径与读法、边界与局限、常见位置，严格零交易指令/目标价/收益承诺）；接入「设置 → 快捷键与帮助」可搜索卡片，并在研判页口径脚注提供「查看术语表」快捷入口（同时修正脚注中遗留的「近 5 个自然年」为「近 10 个自然年」）。
- **报告与证据快照引用 Pack 哈希（`A-16`）**：`MarketSnapshot`、`research::EvidenceSnapshot`、每日研判 `report::render` 与研报 `research::report_markdown` 透传并输出实际使用的 `pack_id` 与 `manifest_sha256`（未使用为 `None`，绝不伪造）。
- **罗盘决策日志复盘提醒（`A-06`）**：`src/research-model.js` 新增 `compassReviewReminder()` 严格日历校验并区分 `overdue`/`today`/`soon`/`scheduled`/`invalid`/`none`，罗盘决策日志与折叠状态 chip 展示纯本地只读复盘提醒（不含交易建议）。
- **2.0 研究 Spike 规格与 1.4.0 真实样本外诊断报告（`A-02` / `A-03`）**：新增 `docs/rules/research-spike-2.0.md` 锁定 6 指数数据就绪矩阵、代表性 ETF 规则、未复权/防未来函数月周线口径、`shisui-compass-analysis/2` 预注册阈值与 8 项 Walk-Forward 准入阻断闸门，并冻结隔离实盘 6 指数 Walk-Forward 诊断验收报告（`docs/acceptance/shisui/compass-walkforward-2026-12-21/report.md`，全部 6 指数 `conclusion_allowed = false`）。
- **1.6.0 数据层基础设施收口（`A-13` / `A-14` / `A-17` / `A-20` 契约）**：
  - 新增 `core::reconcile`（`A-13`）统一多源容差、永不平均冲突值、确定性优先级选主与 `<data_dir>/reconcile_conflicts.json` 原子去重台账；
  - 新增 `core::pit`（`A-20` 契约与审计）统一 `check_pit_visibility` 守卫与全 18 数据集 `pit_audit_summary_at` 诚实登记；
  - 完善数据健康页（`A-14`）：`raw_archive::summarize_at`、`pack_cmd::DataHealth` 与设置页数据健康视图新增 Raw 原始归档、冲突台账、质量告警聚合、PIT 覆盖与增量 ETL 状态；
  - 新增交易日历驱动的 opt-in 增量 ETL `core::etl` 与 CLI `--sync-incremental`（`A-17`，支持 `--dry-run`/`--date`/`--force`、强制隔离 `--data-dir`、休市跳过、水位跳更与重试预算、公告永不默认、opt-in 08:45 任务参数纯函数校验且绝不默认创建系统任务）。

### Fixed

- **持仓导入重复证券代码阻断（`B-17`）**：`src/holdings-model.js` 新增 `findDuplicateCodes(preview)` 并加固 `mergeOcr()` 在同批次存在重复有效代码时直接拒绝返回错误（不再静默覆盖前一行）；导入预览界面实时标红重复代码行（`.row-duplicate` + `aria-invalid` + `#import-dup-hint`），在 `mergePreview()` 入口阻断落盘并把焦点移至首个重复代码输入框，改码或删行后就地恢复计数不重建 DOM。
- **罗盘真实数据装配与 CSIndex PE 预热修复（`A-03` 实盘诊断暴露）**：`data/kline.rs::csindex_kline_uncached` 在拉取 CSIndex 全量 `index-perf` 日线时同步经 `valid_pe_db_rows`（单日无冲突且全值域有效）预热 SQLite `index_valuation` 并将 CSIndex `index-perf` 超时调至 25s（`http_text_with_timeout`），根治 `000016` 紧随其后二次 1.75 MB 请求超时回退至 `danjuan` 周频的问题；`compass/analysis/real_data.rs` 改为透传实际 `active_source`（修复 `399006` 与降级场景 PE/ERP/股息错标 `"csindex"`），非 `399006` 发生降级时显式记录 `PE_SOURCE_FALLBACK:*` / `DIVIDEND_SOURCE_FALLBACK:*` 缺口。

- **全面审查 P3 修复批（7 项，`P3-01`..`P3-07`，本地提交未发布，版本保持 1.5.3）**：
  - **安全与更新链（`P3-01`..`P3-03`）**：`update::check()` 入口增加 `cleanup_stale_staging_in` 尽力清理历史 `ShisuiUpdateAgent-<32hex>.exe` / `Shisui-Setup-<32hex>.exe` 暂存残留，且 `update_agent.rs` 在读校验失败时清理暂存包；`serve.rs` 增加 `single_utf8_header` 拒绝重复/非 UTF-8 `Host`/`Origin`、`connection_owner_pid` 改用 `offset_of!` + 长度边界校验消除空表 UB、`main.rs::app_status` 在隔离模式下跳过宿主机 `schtasks_query()`；`winutil.rs` 改用 `ptr::read_unaligned` 读取 `VS_FIXEDFILEINFO`、`publish_update.ps1` 强制校验 64 位十六进制 `helper_exe_sha256` 并捕获 `AbandonedMutexException`、`init_update_signing.ps1` 改用临时文件生成与 ACL 校验后再原子替换。
  - **AI / CLI / 数据层诊断（`P3-04`..`P3-05`）**：`ai_models::parse_models_list` 改用 `BTreeSet` 消除 $O(n^2)$ 去重；`ai_providers::save_provider_to` 在复用旧 Key 时按最终有 Key 状态重跑 HTTPS 校验；`quota.rs` `mask_email` 无 `@` 时改用 `mask_github_login` 且对 OpenCode Key `.trim()`；`main.rs` `TASK_OP_IN_PROGRESS` 引入 RAII `TaskOpGuard`；`cli.rs` `--version-info` 拒绝 `-` 开头标志当作路径；`valuation.rs` 对 `Status::Stale` PE 写入 `reason="DATA_STALE"`、冲突抹掉唯一共同日返回 `SPREAD_DATE_CONFLICT`、摘要优先判断 `breadth_stale`；`report.rs` Section 七保留 `origin`/`reason`；`data/http.rs` 显式拒绝 `status >= 300`；`macro_feeds.rs` 宽基快照写入 `core_date`；`kline.rs` 增加 `is_finite()` 校验；`holdings_import.rs` 拦截极端 `amount / shares` 溢出。
  - **前端无障碍与体验（`P3-06`）**：`watchSystemTheme` 加 `try/catch`；持仓加载/错误态先调用 `disposePanelChart()`；非详情弹层跨 1280px 缩窄时清理 `state.detailCode` 防止吃掉下次 `Esc`；研判错误折叠堆栈与复制按钮先经 `redactDiagnosticText` 脱敏；外观面板切主题/密度/动效重绘后归还焦点；AI 编辑器校验失败设置/清除 `aria-invalid` 与 `aria-describedby`；`#btn-toggle-task` 加忙态防双击；`#btn-about-open-data` 错误改写 `#diagnostics-status`；`closeSheet()` 复位 `state.closeChoiceOpen`。
  - **文档同步、断链与路径脱敏（`P3-07`）**：对齐 `compass.rs` 就绪矩阵 10 年 PE 窗口与蛋卷许可说明；更新 `UX-CONTRACT.md`、`DESIGN.md`、`README.md`、`PRODUCT.md`、`installer/payload/README.txt` 与 `docs/PLAN.md`（T5 状态、反斜杠与 92 行一致）；修复 6 处文档断链并脱敏 2 处开发者路径泄露。

### Notes

- P3 审查修复验收记录：[audit-p3-2026-12-21](docs/acceptance/shisui/audit-p3-2026-12-21/report.md)。隔离 `$env:APPDATA` 下完整 `scripts/test.ps1 -Smoke` 通过（Rust `shisui` 593 passed / 1 ignored + `shisui-setup-helper` 16 passed = 609 passed；Node 11 `node --check` + 10 套件 210 passed；`clippy -D warnings` 0 警告；`SMOKE_OK` / `TEST_OK`）；未触碰 `Cargo.toml`/`Cargo.lock` 与 `docs/PLAN.md` §8（11 项仍 `[ ]`）。
- `B-17` 与术语表批次验收记录：[b17-glossary-2026-12-21](docs/acceptance/shisui/b17-glossary-2026-12-21/report.md)。隔离 `$env:APPDATA` 下完整 `scripts/test.ps1 -Smoke` 通过（Rust 609 passed / 1 ignored；Node 214 passed；`SMOKE_OK` / `TEST_OK`）；同时已对历史实验分支 `recover/qoder-floating-ui`（`73db989`）建立本地归档 tag `archive/qoder-floating-ui-2026-12-12` 并清理分支。
- 批次 2 收口与隔离补测验收记录：[batch2-remediation-2026-12-21](docs/acceptance/shisui/batch2-remediation-2026-12-21/report.md)（`A-16`/`A-06`/`B-38`/`B-04`/`C-10`/`C-13`）。隔离 `$env:APPDATA` 下完整 `scripts/test.ps1 -Smoke` 通过（Rust 598 + 16 = 614 passed / 1 ignored；Node 216 passed；含 `SERVE_STOPPED_REFUSED_OK`/`SERVE_RESTART_OLD_TOKEN_401_OK`/`SERVE_RESTART_RECOVERY_OK`/`SMOKE_OK`/`TEST_OK`；CI `50794396061` `success`）。
- 路线 A（`A-02` + `A-03`）验收记录：[compass-walkforward-2026-12-21](docs/acceptance/shisui/compass-walkforward-2026-12-21/report.md) 与 [research-spike-2.0.md](docs/rules/research-spike-2.0.md)。隔离 `$env:APPDATA` 下完整 `scripts/test.ps1 -Smoke` 通过（Rust `shisui` 600 + `shisui-setup-helper` 16 = 616 passed / 0 failed / 1 ignored；Node 216 passed；`clippy -D warnings` 0 警告；`SMOKE_OK` / `TEST_OK`）。
- 1.6.0 数据层收口批验收记录：[data-layer-160-2026-12-21](docs/acceptance/shisui/data-layer-160-2026-12-21/report.md)（`A-13`/`A-14`/`A-17` 关闭 + `A-20` 统一 PIT 契约与审计）。隔离 `$env:APPDATA` 下完整 `scripts/test.ps1 -Smoke` 通过（Rust `shisui` 612 + `shisui-setup-helper` 16 = 628 passed / 0 failed / 1 ignored；Node 217 passed；`clippy -D warnings` 0 警告；含 `ETL_DRY_RUN_CLOSED_OK`/`ETL_DRY_RUN_TRADING_OK`/`SMOKE_OK`/`TEST_OK`）。

## [1.5.3] - 2026-12-21

> 本次为 1.5.x 小版本（patch 更新）：交付上证50 最小研究卡（只读）与手工财报 CSV 导入，并完成全面审查 **40 项修复（P0 1 / P1 22 / P2 17）** 及测试/CI 门禁加固；**不占用、也不宣称完成原 1.6.0 路线图**（`docs/PLAN.md` §8 仍为 11 项 `[ ]`）。剩余 7 项 P3 暂缓。

### Added

- **上证50 最小研究卡（只读）**：静态官方 000016 名单快照 `2026-12-16`（CSIndex `000016cons.xls`，50 只唯一代码/名称，来源 URL/获取时间/SHA-256 记于验收记录），随仓库 `docs/reference/sse50-constituents-2026-12-16.csv`；`sse50-card/v1` 五类行业模板（银行/保险/券商/周期/消费）+ 不确定时「待归类」；校验拒绝重复/缺失/非法行。更新名单只走人工提交。
- **上证50 专用手工财报 CSV 导入**：冻结 15 列 `stock_code,period_end,disclosed_at,report_type,currency,unit,revenue,net_profit,operating_cash_flow,capex,equity,total_liabilities,total_shares,dividend_per_share,roe`；dry-run 只读预览 + 逐行错误 + 版本差异动作（insert/new_version/update_same_version）；确认导入复用现有 `research::normalize_financial` 与 schema v3 `stock_financials_versions` 事务（保留版本与 PIT、同事务回滚）；不改现有财报导入行为。仅 Tauri 桌面可用，`--serve`/demo 禁用并标「仅桌面版」。
- **四类只读证据卡**：质量卡（3–5 年年报、ROE/累计经营盈余/杠杆/分红事实、金融模板豁免与原因码）、估值卡（只用本地可见 PE/PB/股息率 + as_of + source，30 天过期视同暂无，不联网）、风险卡（模板特定风险清单与缺失原因，不猜测）、缺口卡（缺失字段/过期/无 PIT/待归类/模板不适用聚合）。结论只用「值得研究/需要更多证据/不在能力圈」，不评分、不提供交易方向/目标/仓位类内容。
- **研判页新增「上证50研究」子页签**（与「沪深300研究」并列，不新增顶级导航）：只读静态名单 + 四张卡；独立 CSV 表单与只读槽位分离，T3 后台刷新不覆盖表单；`get_sse50_research` 只读命令同步 commands.rs/wrapper/main.rs 与 demo 缺失分支；`preview_sse50_financials_csv`/`import_sse50_financials_csv` 仅 Tauri 注册，dispatch 与 web-adapter 显式 unsupported，`research-model` desktop-only 策略覆盖。

### Fixed

- **全面审查 P0+P1 修复批（23 项，本地提交未发布，版本保持 1.5.2）**：
  - **前端交互与 T3 边界（`P0-01`、`P1-06`..`P1-08`）**：修复 `bindAiEditor(panel)` → `bindAiEditor(editor)`；拆分 `#sse50-picker-slot` 到 `#sse50-research-readonly` 外并修复搜索清空、AI 提供商重绘与错误横幅焦点归还；离开 `holdings` 时清空/隐藏 `#detail-panel` 并限定 `#etf-verify` 查询作用域；新增 `.sse50-fact*`、`.hs300-*` 及 `.check-item.with-action` 替代旧类复用（窄屏可换行不隐藏）。
  - **安全与数据目录隔离（`P1-01`、`P1-03`）**：统一 `store::is_disallowed_local_path` / `normalize_path_for_compare` / `is_same_or_inside_dir`，在 `create_dir_all` 前后校验真实 `%APPDATA%\ashare-quant` 及其子目录/尾斜杠变体；`import_pack_to_db_at` 限制在 `data_dir` 内并拒绝 disallowed 路径；`--serve` 阻止外部 `pack_dir`/`packDir`；补充更新包路径越界、AI 端点/请求头收敛、预览文件体积限制、`schtasks` 绝对路径与 `dev_ocr_test` debug-only 防护。
  - **安装器、原生助手与发布构建（`P1-02`、`P1-04`、`P1-05`）**：`task_migrate.rs` 通过 `system32_exe` 解析 `%SystemRoot%\System32`；新增 `prune-obsolete` 清理多跳升级遗留文件/空目录并补全自检 #18；`conflict_check.rs` 允许现代升级中的 `使用说明.txt` 与 `task_setup.log`；`build.rs` 与 `check_versions.ps1` 严格校验 `version.4th` 与 UTF-8 BOM；`build_release.ps1` / `publish_update.ps1` 加入 `--version-info` 运行时版本校验。
  - **Core 数据、Pack 与 SQLite 并发/PIT（`P1-09`..`P1-14`）**：SQLite 降级传播 `stale` 与 `degraded_note`；K 线抓取预留 `datalen.saturating_add(5)` 余量；`kline_target_in` 跨年加载交易日历并跳过休市日；增量 Pack 保留 `conflict_checked` 的 `false`；`sync_csindex_constituents_snapshot` 关闭移出成分并修正 `query_index_constituents_at` 按 `(index_code, con_code)` 分区防止已关闭行复活；`open_at` 前置 `PRAGMA busy_timeout = 5000` 并加 `MIGRATE_LOCK`，备份改用 `atomic_backup_to`；`migrate()` 标为 `#[cfg(test)]`。
  - **罗盘、研报与财报抓取（`P1-15`..`P1-20`）**：`check_completed_macd` 拒绝未收完周/月 bar；`pe_series_outcome` 与 `precompute_pe_days` 排除越界/冲突/混合无效日；`SamplingMode::QuarterlyEnd` 强制非重叠 `horizon` 间隔；移除用实时 `meta.total_shares`（`f84`）回填历史报告总股本的行为；保持 SQLite schema v3，在线解析 `TOTAL_ASSETS` 写入 `total_assets`，缺失时在 `compute_multi_period_quality` 回退代理负债率并附明确警告；分红表失败时通过 `upsert_stock_financials_with_options(..., !bonus_available)` 使用 `COALESCE` 保留已有 `dividend_per_share`。
  - **冒烟、静态守卫与 CI（`P1-21`、`P1-22`）**：`report.rs` 离线测试改用 `data::today_yyyymmdd()` 且固定 `force = false` 避免联网读实盘价；`serve.rs` `open_browser` 在 Windows 上改用 `%SystemRoot%\explorer.exe`；`smoke_release.ps1` 输出 `SMOKE_EXE` 绝对路径与 SHA-256 并使用 UTC+8 缓存日期；`check_no_hidden_powershell.ps1` 升级为递归扫描 `src-tauri/src/**/*.rs` + `build.rs` + `setup.nsi`、状态机剥离注释/字符串与 payload ASCII+UTF-16LE 扫描；CI 第 124 行显式传入 `-ExePath`。

- **全面审查 P2 修复批（17 项，6 个代码提交，本地提交未发布，版本保持 1.5.2）**：
  - **安全与并发（`P2-01`..`P2-07`）**：`ocr.rs` release 禁用 `CARGO_MANIFEST_DIR` 回退、单句柄有界读取与格式白名单/`image::Limits`；`report_target_within` 在 `canonicalize` 前拦截 UNC/设备路径；`--serve` 对 `!same_user` 立即断开且 `early_reject` 补 `Connection: close`；`explorer_exe()` / `cmd.exe` 解析 `%SystemRoot%` 绝对路径；`ai_endpoint.rs` 补齐 IPv6 过渡网段、混淆主机与 `@`/`\`/溢出端口拦截；`ServeDataDirLock` 改用 `share_mode(0)` 独占 `.serve.lock` 文件锁。
  - **安装器、更新代理与计划任务（`P2-08`..`P2-11`）**：`conflict_check.rs` 前置 `symlink_metadata` 拦截重解析点与 `read_dir` 权限错误；`setup.nsi` 将目录冲突检查移至 `MUI_PAGE_CUSTOMFUNCTION_LEAVE`、补齐静默卸载 `/SD IDOK` 并删除死分支；`update_agent.rs` 持有 PID 句柄并校验映像路径、`--version-info` 加 15s 超时、`/UPDATEVIEW` 非致命提示改 `DetailPrint`；`task_migrate.rs` 与 `main.rs` 仅读取 `<Settings>` 下的 `<Enabled>`。
  - **研究证据、罗盘与财报抓取（`P2-12`..`P2-14`）**：`hs300.rs` 权重/份额查询改用 `cutoff`、新增 `query_announcements_for_codes_at` SQL 排序截断、校验 `prev.provisional`/`prev.unit` 与跨年日历；罗盘与 `etf_metrics.rs` 补齐 `<= eval_date`、`STALE_AFTER_DAYS` 过时检测、`difference.is_finite()` 与独立 `ah_premium_pct` 指标 ID；研报禁用词收紧单字 `"无"` 边界、快照归一化与空日期守卫、`financial_fetch.rs` 传递 `org_type`、`sse50.rs` 拒绝负负债与负每股分红。
  - **行情路由、Pack 与日报口径（`P2-15`）**：`routed_kline_uncached` 接入 `"eastmoney"`；`parse_breadth_em`/`breadth_legu` 拒绝空/非法日期；`csindex_pe_series_with` 改独立缓存键 `csindex_pe_{code}`，组合审阅与日报统一改调 `index_pe_series_for`；空 `margin.as_of` 不入包并记缺口；`pack::rollback` 单调回退更老包；`import_pack_to_db` 财报主表加 `disclosed_at >=` 保护并直接 upsert `stock_financials_versions`；日报 `portfolio::review` 段显式披露正成本口径与零/负摊薄成本差异（保留 `92a6d34` 组合汇总负摊薄成本口径）。
  - **前端边界、测试隔离与 CI 门禁（`P2-16`..`P2-17`）**：研判页新增 `#research-status-slot`、`writeReadOnlyHtml` 在 `onBeforeWrite` 内按守卫销毁 `idxChart`、`#update-sheet-body`/`#ai-body` 补 `class="sheet-body"`、`setImportControlsDisabled` 保留 `!IS_TAURI` 禁用 `#btn-pick`、HS300/SSE50 在 `finally` 复位 `loading` 并持久化 `syncMsg`/忙态；`report.rs` 测试改用隔离日历与固定日期；新增共享 `scripts/check_licenses.ps1`；CI 移除 `-SkipRealAppData` 并隔离 `$env:APPDATA`；`smoke_release.ps1` 逐层解包 `SocketException` 校验预期断连；`check_versions.ps1` 校验 `1.5.2-web`；`contract-sync.test.js` 覆盖成员 `.invoke(...)`；7 个安装器自检补 `try/finally` 清理并实测 `setup.nsi` 归属守卫；`install_ops.rs` 补 `uninstall_manifest` 单测；补 SSE50 `vm` 运行时测试。

### Notes

- 验收记录：[sse50-minimal-2026-12-17](docs/acceptance/shisui/sse50-minimal-2026-12-17/report.md)。本地测试门禁通过（Rust 550 passed / helper 6 / Node 199 passed），隔离 debug `--serve` 真实入口通过只读/本地估值/桌面专用拒绝探针；**真实 Tauri/WebView2 新页签视觉交互与桌面 CSV 确认导入写盘的 GUI 路径为 NOT_RUN**，需后续在可用桌面/发布前验收；安装版 1.5.2 未替换。
- P0+P1 审查修复验收记录：[audit-p0-p1-2026-12-20](docs/acceptance/shisui/audit-p0-p1-2026-12-20/report.md)。隔离 `$env:APPDATA` 下 `scripts/test.ps1 -Smoke` 通过（Rust 568 passed / 1 ignored + helper 10 passed / Node 205 passed / `clippy -D warnings` 0 错误 / `NO_HIDDEN_POWERSHELL_OK` / `SMOKE_OK` / `TEST_OK`）；**真实 Tauri GUI 点检、真实 NSIS `/S` 与 `/UPDATEVIEW` 安装/升级/卸载矩阵、真实公网数据源联调仍为 NOT_RUN**；剩余 P2/P3 问题留待下一步处理。
- P2 审查修复验收记录：[audit-p2-2026-12-20](docs/acceptance/shisui/audit-p2-2026-12-20/report.md)。隔离 `$env:APPDATA` 下完整 `scripts/test.ps1 -Smoke` 通过（Rust `shisui` 586 passed / 1 ignored + `shisui-setup-helper` 16 passed / Node 11 `node --check` + 10 套件 209 passed / `clippy -D warnings` 0 错误 / `LICENSE_COMPLETENESS_OK` / `NO_HIDDEN_POWERSHELL_OK` / `SMOKE_OK` / `TEST_OK`）；**真实 Tauri GUI、真实 NSIS `/S` 与 `/UPDATEVIEW` 安装/升级/卸载矩阵、真实公网数据源联调仍为 NOT_RUN**；剩余 7 项 P3 暂缓。


## [1.5.2] - 2026-12-16

> 本次为 1.5.x 小版本（patch 更新）：交付研判页只读「沪深300研究」数据增量与渲染边界修复，**不占用、也不宣称完成原 1.6.0 路线图**（沪深300 完整域/历史成分官方源/全市场广度/自动化定时等仍视为未完成）。

### Added

- **研判页只读「沪深300研究」**：新增只读页签与数据健康/缺口展示，包含 PIT 成分/权重、HS300 广度、ETF 份额估算与公告/财报覆盖；不进入统一评分、不提供买卖/仓位指令、不承诺收益。新增命令 `get_hs300_research`（只读本地库）与 `sync_research_data`（显式手动同步），桌面、`--serve` 与 demo 均已适配；demo 明确显示演示/缺失状态并拒绝写入。
- **SQLite schema v3 与严格 PIT 财报版本化**：首次用新版本启动时自动执行 v2→v3 迁移；迁移前以 `VACUUM INTO` 生成 `<数据目录>/shisui.db.pre-v3.bak` 一致备份，备份不可用或迁移失败即中止且保持 v2；事务幂等。保留同一报告期多披露/修订版本，按 `knowledge_cutoff` 查询当时已知的最大披露版本；在 v3 版本历史起点之前的截止日查询显式标注 `PIT_PARTIAL_RESTATEMENTS_BEFORE_V3`（v2 已覆盖的旧版本无法恢复），不冒充完整历史。新增成份、权重、ETF 份额、个股前复权日线、广度、公告元数据表与 Pack 导入支持。
- **沪深300 PIT 成分与权重**：解析中证指数官网当前成份/权重 `.xls` 快照（仅当前快照，不伪造历史），支持手动/CSV 调整事件导入并校验 `effective_from/effective_to/announced_at/observed_as_of/source`；覆盖起点之前与公告日前查询保持 `missing`，禁止用当前成分回填历史；权重独立记录 `weight_as_of`，缺失不填 0。
- **SSE 官方 ETF 份额与份额变动估算**：上交所官方查询当前唯一已确认份额源（默认 510300），份额按原始十进制字符串保存；深市官方源暂不可用保持 `missing`。`estimated_net_flow_cny` 仅在相邻交易日、最终份额、无拆分/合并标记且当日单位净值可用时按 `Δ份额(万份)×10000×当日单位净值` 计算，并明确标注「份额变动估算，非官方净流入」；否则为空并给出原因（如非相邻交易日、无净值、净值日期不符、临时份额等），不以价格静默替代净值。
- **沪深300 成分等权 MA200 广度**：使用东财 `fqt=1` 前复权个股日线，每只至少 200 个有效收盘样本且最后样本日为目标日；输出 `above_ma200_pct`、`eligible_count/expected_count`、`missing_count`，样本不足为 `partial`/`missing` 且显式说明，缺失不计入分母、不当作“未站上”，无有效样本时占比为空；全市场 A 股广度保持 `missing`。
- **巨潮公告元数据（默认关闭、显式 opt-in）**：按股票按需查询标题、公告时间（转 Asia/Shanghai）、公告 ID、链接、大小与元数据 SHA-256，按 `announcement_id` 去重；不下载/解析 PDF 正文、不重分发、不自动批量抓取，未启用或失败保持 `missing`。
- **CLI 与只读报告段**：新增 `--sync-research`（可选 `--as-of`、`--sources`、`--funds`、显式 `--sources announcements --announcement-codes`、`--data-dir` 隔离）与 `--import-constituents <csv>`；`--report` 末尾追加只读「沪深300研究数据」段，仅使用本地 SQLite，新数据缺失或失败不阻塞既有日报。保留既有单一 16:10 `Shisui Daily Report` 计划任务不变。
- **渲染边界测试与门禁**：新增渲染边界硬规则与 `render-boundary` 测试套件，纳入 `scripts/test.ps1` 与 CI。

### Changed

- **后台刷新不覆盖活动表单**：A 股行情/信号/持仓后台刷新只更新显式标记的只读槽位；持仓编辑抽屉、AI 设置编辑区、纪律确认表单、研报工作台保持 DOM、草稿、焦点、选区、滚动与输入法组合态，不再被后台刷新重置。
- 内部数据层 `core/data.rs` 目录化拆分（纯移动、外部导出与行为不变），为上述研究数据接入降低冲突。

### Fixed

- **陈旧信号响应不再重绘当前页**：`computeSignals` 仅在被版本守卫接受时结束加载并刷新只读槽位；陈旧/不被接受的请求不写业务状态、不触发 DOM 重绘。
- **持仓/AI 取消与确认回滚**：关闭编辑抽屉确认取消保留草稿；AI 设置取消离开保持草稿，确认放弃后真正回滚到已保存值（Key 清空）；纪律保存使用忙态而不丢焦点，保存完成后焦点归还同一控件的“撤销”按钮；研报工作台在输入法组合期间保持稳定。

### 已知边界与未完成项

- 本次不是 1.6.0：原 1.6.0 路线图（沪深300 完整域、历史成分官方源/自动化定时、全市场广度等）仍未完成，PLAN §8 清单与相关路线项保持未勾选。
- 历史成分仅当前快照 + 手动/CSV 调整，覆盖起点前为 `missing`；未接入 Tushare 或第三方整理包；深市 ETF 官方份额暂未确认可用源；未提供 08:45 晨间同步计划任务；全市场 A 股 % above MA200 未做；公告不抓取/解析 PDF 正文。
- 财报 v3 迁移前被 v2 覆盖的旧修订版本不可恢复，相关历史查询显式标注部分覆盖；真实用户库迁移前请保留备份（迁移会自动生成 `shisui.db.pre-v3.bak`，回退时停库后用该备份恢复）。
- 1.5.x 既有更新/安装链路仍要求目标机器具备与当前发行包一致的 Windows 环境；真实 Tauri/WebView2 窗口、真实 OS 输入法、全量 300 股联机及真实计划任务运行等仍为验收 NOT_RUN，详见各验收记录。


## [1.5.1] - 2026-12-16

### Changed

- **更新、安装、卸载与任务迁移链移除隐藏 PowerShell**：应用内更新改由随包分发、release 为 GUI 子系统的原生 Rust 助手 `shisui-setup-helper.exe update-agent` 执行。助手等待旧主程序退出，在 `%APPDATA%\ashare-quant\updates` 独占创建 helper/安装包暂存副本并从副本字节重算 SHA-256（与冻结更新清单不一致即拒绝执行），以只读共享锁定安装包后启动 `/UPDATEVIEW` 可见安装窗口，校验安装器退出码、安装后 FileVersion（前三段一致且第四段为 0）与 `Shisui.exe --version-info` 实际运行版本（四段精确一致），最后写入 `update_result.json`/`update.log` 并重启；仅在全部通过后写 `success`。全程不调用 Windows PowerShell。
- **安装器改呼原生 helper**：删除 `task_migrate.ps1`、`check_install_conflict.ps1`、`write_pending.ps1`、`retire_old_uninstaller.ps1`、`uninstall_manifest.ps1`；`setup.nsi` 的计划任务查询/迁移（quick-xml 解析并保留启用状态/触发器）、进程存在检测（Win32 Toolhelp 快照替代 `Get-Process`）、逐路径归属/冲突预检、`.shisui-pending` 阶段状态、旧卸载入口退役/回滚、清单卸载全部改用 `shisui-setup-helper.exe` 对应子命令。`retire-old-uninstaller` 使用不覆盖目标的重命名：同名恢复件已存在时失败并保留旧入口。
- **打包与自检**：`installer/build_release.ps1` 构建并拷贝 helper，校验 payload/归档内 helper 哈希一致，写入 `helper_exe_sha256` 与 `.shisui-files`（卸载清单）。新增 `scripts/check_no_hidden_powershell.ps1` 运行时静态守卫，接入 `scripts/test.ps1` 与 CI；CI 与本地门禁在安装器自检前构建 helper；7 个安装器自检及 `check_versions.ps1` 全部切到原生 helper 命令；新增 6 项 helper Rust 单测（版本一致/不一致、暂存重哈希、只读共享锁、结果 JSON）。
- **版本 1.5.1.0**：按仓库既有四段约定，Cargo/tauri 为 `1.5.1`、`installer/version.4th=0`，安装器/PE 四段版本为 `1.5.1.0`，发布包与标签为 `Shisui-Setup-1.5.1.exe` / `v1.5.1`。

### Notes

- 已发布 1.5.0.2 及更早版本自身仍含旧 PowerShell 助手：升级到首个携带原生助手的本版本时，首次由旧版本自带助手启动安装器；升级完成后后续更新走原生链路。
- 原生 helper 的暂存副本位于 `%APPDATA%\ashare-quant\updates`（由结果路径/`-StagingDir` 指定，取代旧脚本的 `%TEMP%`），沿用同一用户目录的信任边界与独占创建/只读共享约束。

## [1.5.0.2] - 2026-12-16

### Changed

- **Cargo profile D8050 规避项有守卫**：新增 `scripts/check_cargo_profile_guards.ps1`（纯 ASCII）断言 `src-tauri/Cargo.toml` 的 `profile.dev/test.package.libsqlite3-sys` 与 `profile.dev/test.package.ring` 四段都保留 `debug = false`；`scripts/test.ps1` 在版本一致性检查后调用它，CI 新增同名 step，输出 `CARGO_PROFILE_GUARDS_OK`。隔离副本删除段或改 `debug=true` 时脚本以 1 退出，避免被全局 `CARGO_PROFILE_*_DEBUG=0` 掩盖。
- **契约扫描去盲区（测试侧）**：`contract-sync.test.js` 的 JS 扫描先经字符串/模板/正则感知的注释剥离，注释/字符串/模板里的伪调用不再算数；`inv/invFn/invoke` 首参必须是纯双引号字面量，`inv(cmd)`、单引号/模板/拼接首参都会进入 `errors.unresolvedInvocations`（仅显式登记的两个 `(cmd,args)=>inv(cmd,args)` 包装转发豁免）；Rust 注释剥离覆盖 `dispatch`/`wrapper!`/`generate_handler!`，被注释掉的注册会报未注册；`extractObjectKeys` 改为花括号配对解析；`index.html` 内联脚本纳入扫描。契约套件 16 项通过，参数/返回结构契约仍待办。
- **前后端命令契约补齐注册反向闭包**：`tests/contract-sync.test.js` 抽出纯函数 `analyzeContract(snapshot)`，新增 `frontend ⊆ registered` 与 `wrapper! ⊆ registered` 两条断言；`tests/contract-allowlist.json` 保留 3 个 `desktop_only` 例外并新增初始为空的 `frontend_unregistered_allowed`/`wrapper_unregistered_allowed`（过期或掩盖已注册命令都会报错）；用内存文本变异（删除 `generate_handler!` 的 `commands::get_etf_metrics`、加入假前端调用）验证删除注册会立即失败；全程不写仓库。

### Fixed

- **SQLite 降级不再冒充在线新数据**：`Cached` 透传 `active_source` 并新增 `DataOrigin::Sqlite`（`"sqlite"`）；PE/PB/股息/10Y 国债/两融/AH 溢价/ETF 日线 7 个入口与指数 K 线的 SourceRouter SQLite 回退统一保留 `stale=true`，降级结果不再写入当日缓存；来源状态原因使用 `SQLITE_FALLBACK`，前端 origin 标签新增「本地库（降级）」，来源说明显示「本地库降级（截至 data_date）」，数据模式把 `sqlite` 计入本地来源。
- **AI 模型设置「确认放弃」真正恢复已保存值**：`ai-providers-model.js` 新增纯函数 `draftFromProvider`（丢弃 Key、`isNew=false`）与 `discardDraft`（已保存档案保持选中并重置为保存值；未保存新草稿回退当前/第一个档案；空列表安全返回 null）；`app.js` 新增唯一 `discardAiDraft()`，`confirmLeaveAiDirty` 成功分支调用并在仍停留 AI 设置页时重绘表单；移除 `renderAiPackagePanel` 的无条件 `aiDirty=false`，不再出现只清标志却保留脏草稿。
- **财报库 schema v2：同一报告期只留最新披露版本**：`CURRENT_SCHEMA_VERSION=2`；v1→v2 迁移先用 `VACUUM INTO` 做一致备份（路径不可用时中止迁移，失败事务回滚且旧表/版本 1 保留），按 `(stock_code, period_end)` 保留最新披露版本并合并重复；`report_type` 由报告期推导为 `annual/semi/q1/q3/interim` 规范枚举；`disclosed_at == period_end` 的旧回填行保守置空；`schema_migrations` 追加 2，再次打开幂等；检测到数据库版本高于程序时返回 `DATABASE_SCHEMA_TOO_NEW`。`upsert_stock_financials` 与 Pack 导入改为 `ON CONFLICT(stock_code, period_end)` 全字段 `excluded.*` 覆盖（不再 COALESCE 混版本）；在线财报四张核心表任一失败即视为不完整抓取（不解析/不落库），在线与 DB 回退共用同一规范 `report_version`。回滚步骤：停止应用后删除 `shisui.db-wal`/`shisui.db-shm`，用 `<data_dir>/shisui.db.pre-v2.bak` 覆盖 `shisui.db`（详见本轮验收记录）。
- **财报披露日（PIT）严格校验**：Pack 导入在开启事务前预检全部 `StockFinancials` 行，`disclosed_at` 缺失、非 `YYYY-MM-DD`、非法日历日或早于报告期时整包拒绝（`PACK_STOCK_FINANCIALS_DISCLOSED_AT_INVALID`，不导入任何行/watermark），不再回填为报告期末；`fetch_stock_financials_with_fetcher` 的在线与 DB 降级结果统一经 `filter_as_of(eval_date, false)` 后再落库/返回，`latest_report`、`metrics` 与多期指标只来自可见报告。新增内部定日 `fetch_stock_financials_with_fetcher_eval` 便于边界测试。
- **估值剪刀差必须同日且可用**：新增 `valuation::valuation_scissors_from_series` / `valuation_scissors_detail_from_series`，复用 `pe_assess` 判定 000300 与 000905 的 PE；两者须同为 `Available`、`pe` 有限、`as_of` 非空且相等，任一过期/样本不足/最新日无效（含 -1 哨兵）或日期不同即缺失。`data.rs` 的 `latest_pe_point` 旧旁路、`ReviewInput`/`MarketSnapshot` 手算以及罗盘真实诊断的 `latest_pe` 全部改走同一 helper；观察/快照序列化字段不变，旧 `compute_valuation_scissors` 仅作纯计算使用。
- **多期财务质量只按年报口径**：`compute_multi_period_quality` 在按评估日过滤后只取 `period` 以 `-12-31` 结尾的年报进入最近 5 期窗口；东财中报/季报的 YTD 累计值不再混入累计 OE、ROE 统计、连续高 ROE 期数或分红连续性，`periods_used` 表示年报期数。最新季报仍可作单期最新报告展示；只有季报没有年报时多期指标缺失并给出 `NO_ANNUAL_REPORTS_AS_OF`，无任何报告仍为 `NO_REPORTS_AS_OF`。
- **数据源能力矩阵与熔断隔离**：移除未实现的 `cnindex` PE/PB/股息、`chinabond`（10Y 国债备源）、`cninfo`（个股财报备源）占位注册，注册表只保留真实可执行源；`CircuitBreaker` 状态改为 `(DatasetId, source_id)` 维度，同一上游源在不同数据集之间不再互相熔断；数据健康 `circuit_open` 按对应 dataset 检查，API/界面字段不变。

## [1.5.0.1] - 2026-12-14

### Added

- **本地 SQLite 增量底座**（`<data_dir>/shisui.db`，WAL + 幂等迁移）：`index_daily` / `index_valuation` / `macro_series` / `etf_daily_nav` / `stock_financials` / `sync_watermark` / `portfolio_ledger` 七张表；Pack v1 → SQLite 事务化幂等导入（空库启动自动播种 + 设置页手动触发）；缺失值一律保留 `NULL`，财报查询严格 `disclosed_at <= eval_date`。
- **可执行数据源路由 `SourceRouter`**：多源优先级故障切换、熔断（10 分钟内连续失败 ≥3 次冷却 5 分钟），全源失败时降级读本地库并标 `stale = true`；预留 `tushare` / `lixinger` Token（脱敏展示，未配置时自动跳过）。
- **数据补齐**：创业板指 PE/股息率、六大核心指数 PB 与 PB 分位（激活 `implied_roe_proxy`）；个股 3–5 年多期财报自动抓取（东财 F10，银行等金融股自动豁免 OE 类指标）；AH 溢价 5 年历史分位。
- **罗盘 ETF 产品层**：20 日平均成交额、当日折溢价、60 日除息跟踪误差接入真实数据。
- 设置页数据健康新增逐数据集当前来源、本地库最新日期与降级/熔断状态。

### Fixed

- 宽基/成长指数不再因股息率差 ≤ -1.0% 被判为高估（仅红利类指数使用该绝对锚）；MA200 收盘持平时显示「持平 MA200」。
- ETF 规模快照日期晚于评估日时不再注入未来数据。
- 行情抓取的连接层 SSRF 防护放行代理 fake-ip 段（198.18.0.0/15），避免开启 TUN/fake-ip 的用户全部行情失败；抓取 Agent 复用连接池。

## [1.5.0] - 2026-12-13

### Added

- **个股多期财务质量与防未来函数（`shisui-research-snapshot/2` / `shisui-financial/2`）**：
  - 新增 `FinancialSeries::filter_as_of(eval_date, strict_backtest)`：`disclosed_at > eval_date` 硬剔除，严格回测模式下禁用缺披露日财报，实盘展示模式下附带警告。
  - 新增 3–5 年多期评估 `compute_multi_period_quality` 与 `build_stock_series_snapshot`：输出所有者盈余近似 `OE_proxy = operating_cash_flow - |capex|`、累计 `OE/净利比`（含净利非正双负防护）、ROE 中位数/最小值/标准差、连续 `ROE >= 15%` 期数、非金融高杠杆高 ROE 预警、分红连续性与净股本变化率，并在存在 2 期以上保存财报时接入 `build_research_snapshot`。
  - 银行/保险/券商等金融行业强制豁免 `OE_proxy`、`free_cash_flow_proxy` 与 `cum_oe_ratio` 失真惩罚（标为 `not_applicable` / `FINANCIAL_SECTOR_EXEMPT`）。
- **Tier 1 宏观与结构风向标**：
  - 注册 `DatasetId::AhPremium` 并接入东方财富 HSAHP AH 股溢价指数（`parse_eastmoney_kline_close` / `ah_premium_info`）与沪深300/中证500 PE 估值剪刀差（`compute_valuation_scissors`），在市场观察中新增 `macro:margin_pct_float`（`<2.0%` / `2.0%–3.0%` / `3.0%–4.0%` / `>=4.0%` 四档杠杆观测）、`macro:ah_premium` 与 `macro:valuation_scissors`。
  - 在 `ContextAnswer` 与 `MarketReview` 预留 Tier 2 `BuffettIndexReserve` 与 `SupplyDemandReserve` 结构。
- **组合集中度与成本汇总**：`portfolio.rs` 与 `report.rs` 新增单标的超 40% 集中度警告及组合成本/盈亏统计（含缺失/非正数量明细）。

### Changed

- **罗盘投资内核升级（`shisui-compass-analysis/2`）**：
  - PE 分位回看窗口由 5 年扩至 10 年（`PE_PERCENTILE_WINDOW_YEARS = 10`）；新增指数股息率差（`index_dy_spread`）与 PB 分位槽位（`index_pb_percentile`）。
  - **剥离右侧技术门控**：移除 `UndervaluedConfirmed` / `UndervaluedUnconfirmed`；新版 `ValuationState` 固定为 `deep_undervalued` / `undervalued` / `fair` / `overvalued` / `insufficient_data` 联合阈值表，PE ≤20% 但绝对锚缺失时保守封顶为 `undervalued`。
  - `TrendAnswer` 降级为正交背景观测（`role_note`），仅在高估区间叠加高量能（`>=80%`）与动量转弱时产出 `stagnation_warning`；存在正 `PB` 与 `PE` 时在 `QualityAnswer` 输出 `ImpliedRoeProxy = PB / PE`（明确不参与评分）。
  - **Walk-Forward 非重叠与多折扩展**：新增 `SamplingMode`（`NonOverlapping` / `MonthlyEnd` / `QuarterlyEnd`、`WF_MIN_NON_OVERLAPPING_OOS = 12`）、默认 3 折扩展窗口 `WalkForwardFold` 与 `CrossFoldStateSummary`，显式披露未复权/不含分红价格口径并保持 `conclusion_allowed = false`。
- **交易日历与周/月线完成判定**：`compass.rs` 与 `check_completed_macd` 接入 `TradingCalendar::last_trading_day_in_range`，周五收盘/节前/月末最后交易日当日即可确认当期 completed bar。
- **前端视图与演示夹具同步**：`research-model.js`、`web-fixtures.js`、`app.js` 与 `layout.css` 同步支持 v2 状态与 Tier 1 宏观字段展示，并弱化持仓表短期技术标签视觉权重。

### Fixed

- 修复本地算法与边界 8 项缺陷：财报 `cash_profit_ratio` 非正基数屏蔽、报告文本否定句式红线校验（`contains_unnegated_banned`）、`capex.abs()` 现金流折算、市场温度 MA60 连续映射与分级风险提示（去除仓位指令）、代表 ETF 规模+20 日成交额双档优选（红利低波切换至 `563020`）、`signals.rs` 对称 ±5% 阈值与 `tech:vol20`、ETF 跟踪指标 `BTreeMap::range` 窗口优化与除息跨日剔除、市场冲突范围收口至核心宽基指数。

## [1.4.0.12] - 2026-12-12

### Fixed

- 早拒路径（401/403/405/415）在返回响应前启动 64 KiB / 2 秒有界后台排空，修复请求体晚到时连接被复位（.NET 记为 KeepAliveFailure）导致的 CI smoke 偶发失败。
  - 残余：请求体超过 64 KiB 或晚于 2 秒仍可能复位；`Expect: 100-continue` 不排空。

## [1.4.0.11] - 2026-12-12

### Security

- 收紧后端文件路径校验与选择器白名单，限制文件与 HTTP 响应读取上限。
- 校验 AI 服务端点域名与协议，并在 `--serve` 数据目录覆盖模式下隔离本地配额读取。
- 补齐前端 HTML/SVG 转义、移除全局脚本中的桥接 Token 暴露并统一 Web 适配器行为。

### Fixed

- 加固更新文件锁与版本边界校验，统一交易日历与报表计算为 UTC+8 口径。
- 修正负摊薄成本计算、`percentile` 与罗盘性能瓶颈，以及后台线程生命周期收口。
- 修复前端并发请求竞态、图例与图表生命周期清理及模型选择器无障碍契约。
- 修正布局裁剪、粘性表头间隙、深色模式对比度、响应式断点与 `prefers-reduced-motion` 支持。
- 修复安装器 4 段版本号一致性校验与路径尾部斜杠处理，并收紧 CI 冒烟检查与许可证核验。

### Changed

- 深化「宋刻书卷 × 朱砂账簿」视觉体系，更新纸墨配色的 ECharts 图表主题。
- 同步更新用户手册、设计规范、UX 契约与第三方许可证声明。

## [1.4.0.10] - 2026-12-11

### Changed

- 设置页改为分组导航与卡片式工作区：新增主题预览、双栏设置卡、存储/Pack/健康分栏、版本/更新分栏；宽屏内容上限提升至 1680px，窄屏导航转为横向滚动。

## [1.4.0.9] - 2026-12-11

### Fixed

- 设置页宽屏布局：右侧内容改用全局 `--content-max` 并居中，不再固定为 820px 后长期左对齐留白。

## [1.4.0.8] - 2026-12-11

### Added

- 界面：证据账簿改版三批全部合入（全局壳与单一状态源、总览、持仓列表与相邻详情、罗盘分栏与定位；导入三步、研判摘要与工作台五步、每日研判三卡；设置/弹层统一、数据健康摘要、更新分步）。
- 罗盘：新增 `HISTORICAL_SERIES_INCOMPLETE` 阻断项与中文标签。

### Fixed

- serve：数据目录跨进程单实例锁；拒绝不带 revision 的 `save_holdings`；所有响应带 CSP 与 `X-Frame-Options`；连接数上限与请求头超时；同用户/会话校验移出 accept 循环。
- 持仓/OCR：`pick_image` 引用保留契约，当前批次原图不再被后续失败批次淘汰；演示端保存用 `navigator.locks` 跨标签页串行化，并在锁内等待跨渲染进程的 `localStorage` 写入可见（真实双标签页 5/5 轮不再丢写入）。
- 行情：当日缓存命中须通过目标日完整性校验，否则重抓（带重试窗口）；ETF 历史序列同样套目标日；短序列不再挡住更长备源；目标日之后的盘中行改为截断，不再让盘中温度被判「数据过期」；缓存按 30 天清理；交易日语义固定为北京时间；日历未覆盖年份不再把周末当目标日。
- Pack：manifest 记录每个文件是否执行过同日冲突检测，未标记的旧包国债序列不再当作有效值。
- 罗盘：ERP 要求共同日在评估日 7 日内，PE/股息/国债按既有上下限拒绝域外值；评估截止独立于供应商末行，历史未覆盖时进入阻断。
- 安全：SSRF 块表补 IPv4 兼容地址与 NAT64；更新助手脚本改为独占创建，不再跟随符号链接；OCR 尺寸检查与解码改用同一份字节。
- 前端：提交队列 `recompute` 契约修正（此前每次提交都抛被吞掉的 TypeError）；OCR 预览、ETF 核验链接与额度卡属性改用白名单/转义；缺失成本不再被伪造成 0；技术观察标注「未复权、不含分红」。
- 安装器/CI：卸载项 `DisplayVersion` 写四段；冲突自检不再依赖本机硬编码路径，缺夹具时显式跳过。

## [1.4.0.7] - 2026-12-08

### Fixed

- 安装器：计划任务创建失败（`schtasks` 非 0）时写日志、交互提示并设置安装退出码 9，不再显示成功；静默安装同样返回非 0。
- 更新：`prepare_update` 冻结版本/SHA/包路径，`install_update` 不再读 `latest.json`；安装前重哈希；安装后通过 `--version-info` 回读四段运行版本，同三段不同修订不再误判。
- serve：API 访问绑定当前 Windows 用户/登录会话（按客户端 TCP 连接方向取所有者 PID，再比对 SID/session），其他用户即使拿到页面 token 也拒绝；默认数据目录隔离保持。
- AI：连接层 DNS 解析拒绝本机/内网/保留地址（SafeResolver），关闭自动重定向，仅允许同源且重新校验；携带 Key 强制 HTTPS；研报工作台、AI 解读卡与弹窗统一显示具体外发范围（快照/共享报价/技术观察/财报字段数值，不含成本、份额与报表原文件；本地研报不联网）。
- 更新界面：安装前确认；`prepare_update` 后再次复核目标版本/文件/SHA，与确认时不一致就停止并重新确认，避免确认 A 却安装 B。
- 模型设置：进入设置或展开额度不再自动查询；新增「查询额度」按钮（仅当前档案有 Key 时可用），档案保存/切换/删除后作废旧结果，查询期间切换档案会丢弃旧响应。
- CI：release build/metadata 加 `--locked`；CI 增加安装器自检、locked 构建与运行入口 smoke；新增 `scripts/smoke_release.ps1`。
- 研报工作台：`ai_degraded` 显示降级原因，不写成校验失败；旧 bundle 保持原样。

## [1.4.0.6] - 2026-12-06

### Fixed

- 研报校验改为单一幂等入口：先在原始字段收集全部错误再剔除未知引用，首次错误只增不减；混合合法/未知引用仍一致失败。
- 标题、范围、概述、发现、矛盾、缺口、待核对清单、免责声明、降级原因与快照标识全部纳入禁用表述检查；scope 校验合法值并与快照一致。
- AI 超时/格式错误的降级原因改为独立 `degradation_reason` 字段，不再作为阻断错误；JSON 与 Markdown 均保留，导入也走统一门槛。

## [1.4.0.5] - 2026-12-06

### Fixed

- 乐咕/东财 breadth 全零（即使带日期）判缺失；缓存、Pack、在线同校验；单侧为 0 仍保留。
- 新浪快照 price/pct/amount 改为可空：坏数字不落 0；沪深300 缺涨跌、成交额单字段缺失各自标记 missing；缺价格/涨跌的指数不进入指数快照。
- 量能只校验进入 120 日分位的窗口：窗口内 0/非有限→`VOLUME_INVALID`，日线落后目标日→`VOLUME_LAGGING`；ETF 60 日同样；窗口外历史休市占位行不再污染当前证据。
- 罗盘上下文改用 `data::breadth_current`，与快照共用 missing/stale 语义。
- 罗盘新原因码/blocker 中文标签；`KLINE_INCOMPLETE` 来源行改为「主源不完整/备源不足（target/latest）」；四问卡头显示评估日（同数据日折叠）。

## [1.4.0.4] - 2026-12-05

### Fixed

- `--serve` 强制显式隔离数据目录：省略 `--data-dir` 或指向真实 `%APPDATA%\ashare-quant` 均拒绝启动，避免桌面端与 serve 并发写同一份数据。
- OCR 预览清理保留最近 2 个批次（当前 + 上一批）：复制新截图失败或旧批次晚回时，旧批次原图仍可读取；启动时只清理更旧预览。

## [1.4.0.3] - 2026-12-05

### Fixed

- 罗盘 PE：同日不同值→`PE_VALUE_CONFLICT`，最新无效/为空→`PE_LATEST_INVALID`，最新有效日不等于评估日→`PE_STALE`；不再后行覆盖或回退旧值分档。
- 罗盘 ERP：PE 与国债改为最后一个共同交易日；无共同日→`NO_COMMON_DATE`，取消 ±7 天容忍。
- 罗盘「低估确认」严格按预注册规则：收盘 > MA200 且周线 MACD 柱 > 0；周柱缺失/为 0 或月线为正都不能补确认；月线只保留在趋势卡。
- 评估显式输出 `eval_date`；MACD 特征 `as_of >= eval` → `FEATURE_BAR_INCOMPLETE`；未来特征继续拒绝。
- assessment / walk-forward 报告新增 `HISTORICAL_AVAILABILITY_UNVERIFIED` blocker；历史发布时间未验证时不伪称完整回放。

## [1.4.0.2] - 2026-12-05

### Fixed

- 演示罗盘按所选指数返回四问（同时接受 `indexCode` / `index_code`），未知/空代码报 `FEATURE_UNKNOWN_INDEX`，不再回退沪深300 或串缓存。
- 演示持仓保存加入写入前重读校验：同基线并发保存恰好一笔成功、另一笔 `HOLDINGS_CONFLICT`。
- 指数日线主源要求覆盖目标交易日且最新行 close/volume 有效；不完整时继续备源，全源不完整取最接近并标 `KLINE_INCOMPLETE`，不再用非空历史段冒充当日。
- 量能/点位分位要求完整窗口（上证 120 日、ETF 60 日、约 10 年 2500 日）；短历史显式缺失，不用缩窗分位。
- Pack 装配检测 Bond10 同日冲突值并整段不写入；离线回读同样拒绝冲突行，不再后行覆盖前行。
- Pack 回滚不再依赖当前指针/当前 JSONL 可读；从历史包中选最新完整包。

### Changed

- `ValuationRow.pct` 改为可空；不足约 10 年时前端显示「—」，不补 0。

## [1.4.0.1] - 2026-12-05

### Fixed

- 修复桌面版罗盘「四问证据」读取失败：前端按 Tauri 命令契约传 `indexCode`（`--serve` 的 dispatch 两种键名都接受），不再报 `missing required key indexCode`。

## [1.4.0] - 2026-12-05

### Added

- 新增「罗盘」页（ETF 决策罗盘）：六指数就绪矩阵（沪深300 / 上证50 / 中证500 / 创业板 / 科创50 / 红利低波），展示代表 ETF、备选、规模与费率、证据核验日、许可状态与逐项缺口；缺失/不适用不补 0。
- 单指数四问（估值 / 质量 / 趋势量能 / 纪律）+ ETF 产品证据 + blockers/gaps；仅选中时请求，会话内按指数缓存；固定显示「当前策略结论未认证（conclusion_allowed=false）」，不提供收益判断、目标价、买卖指令或系统仓位比例。
- 本地决策日志：期限、风险预算、计划批次、触发条件、反事实、复盘日期；localStorage 保存/清空/导出 JSON，未保存修改提示与草稿保留；不自动填充、不上传、不写 APPDATA。
- Walk-forward 报告三态（not_run / invalid / valid）：只展示样本与状态计数，不展示收益统计；生成仍仅通过命令行。
- 数据健康条：数据模式、本地 Pack 状态、行情刷新失败提示；顶栏「刷新」在罗盘页生效。
- 只读命令 `get_compass_readiness` / `get_compass_assessment` / `get_compass_walkforward_report`（Tauri 与 `--serve` 均可用）。
- 内置 ETF 证据与六指数真实装配：CSIndex → 新浪 → 腾讯回退，H30269 走 CSIndex 专用路径。

### Changed

- 估值/趋势状态展示中性化（估值居中 / 估值偏低·趋势已确认 / 估值偏高 / 证据不足 等），状态 chip 统一中性色，原始 state id 放 title。
- 计划批次必须是正整数；改正后清除旧校验提示。
- 罗盘缓存按抓取日失效：同日重渲染不重复请求，跨天回页自动重取已选指数；「重新读取」与顶栏刷新强制刷新。

### Fixed

- 修复决策日志未保存输入在主题切换/页面往返时被清空；读取中切换指数无响应；成功加载后无刷新入口；计划批次非法值被静默丢弃。
- 修复读取中「重新读取」按钮失焦（改用 aria-busy 保持可聚焦）；周末/盘前 `as_of` 不等于今天导致每次重渲染重取。

## [1.3.15] - 2026-12-03

### Added

- CSIndex `index-perf` 指数日线主源：000001/000016/000300/000905 按 CSIndex → 新浪 → 腾讯回退；399673/399006 与 ETF 保持新浪 → 腾讯。
- 数据源注册表支持 per-dataset priority，实际来源、回退原因和缓存日期进入 `SourceStatus`。
- 本地 Pack v1：JSONL + manifest、staging 原子切换、sha256/行数/日期校验、保留最近 3 个包、回滚与来源/许可元数据。
- 真实 Pack 装配与四条命令：`get_pack_status`、`get_data_health`、`update_pack`、`rollback_pack`，Tauri 与 `--serve` 均可用。
- 必需/可选数据降级与 offline/cache/pack 回退；top-level `data_mode` 与逐来源 `origin` 进入 JSON/UI 契约。
- 设置 → 数据与缓存新增本地 Pack 状态、更新/回滚、数据健康；总览/研判显示数据模式与来源。
- breadth 增加本地缓存；离线读取与 Pack 校验失败会明确提示，不用零值或旧包冒充当日。

### Changed

- 指数日线来源切换后，报告/估值/结构分化继续按核心日期和共同交易日对齐。
- 包构建显式全量重建；缺失可选数据写入 gaps，不伪造行。

### Fixed

- 1.3.14.2 审计 P1 修复全部包含：持仓 revision 冲突、OCR/文件批次原子化、缺失/stale 证据、spread20 同日对齐、日报目标日/历史保护、研报校验与 ID 路径、`/UPDATEVIEW` 任务状态。

## [1.3.14.2] - 2026-11-28

### Fixed

- 持仓保存加入 revision 冲突检测：两个窗口同时修改时拒绝覆盖，保留草稿并提示重新读取；编辑冲突重读后按原始证券代码定位，避免错行覆盖。
- OCR 与持仓文件导入改为整批原子更新：失败保留上一批图片、行和勾选，不再出现新截图配旧行；dev OCR 钩子正确传递 run ID。
- 涨跌家数空响应不再显示 0/0/0 可用；温度、量能、涨跌家数在缺失或 stale 缓存时显示“—”和原因码，不再把冻结值当有效事实。
- 结构分化按上证50/创业板50 的最新共同交易日对齐，共同窗口不足 21 日时显示不可用。
- 日报按交易日历目标日命名并校验核心行情日；目标日与核心行情日不一致时拒绝生成，目标日报告不会覆盖其他交易日历史。
- 研报生成、保存、导出共用校验门槛：校验错误拒绝写文件；保存/导出使用本地派生 ID 与路径边界守卫，不再使用导入的 snapshot ID 拼路径。
- `/UPDATEVIEW` 更新模式不再在任务不存在时新增日报计划任务；已有任务的启用状态、触发器和迁移失败处理保持原样。

### Changed

- 侧栏日期改为常规日期行，折叠态保留日号/月/周；移除 2×2 日期戳。
- 每日研判日程统一为“每个交易日 16:10（工作日触发；非交易日自动跳过）”。

## [1.3.14.1] - 2026-11-25

### Fixed

- `--serve --data-dir` 现在真正隔离行情缓存（原先仍写入 `%APPDATA%`）。
- 中证指数估值最新行不再因 PE/股息率缺失被整行丢弃；最新缺失会明确显示为不可用，不退回旧日期。
- 股息率「较 20 个交易日前」改用约 20 个交易日窗口内最早有效值，不再误用上一有效日。
- 两融字段缺失不再显示 0：融资余额、占流通市值、20 日变化、近 10 日净买入缺失时显示「—」，真 0 仍保留；旧 `margin` 缓存不再读取。
- 10 年期国债来源状态改为「东方财富」，不再误标「中债/中证」。
- `--serve` 模式拒绝 `set_daily_task`，不会误改宿主机计划任务。
- 普通 http 静态页恢复网页预览演示模式；serve 每日研判卡副标题改为「计划任务仅桌面版」。

## [1.3.14] - 2026-11-24

### Added

- 单栏可折叠侧栏（rail）：展开 216px / 折叠 56px，品牌、日期、四个顶级页面、主题/设置、版本与折叠按钮集中在一条 rail；折叠状态写入 `localStorage["cm-rail"]`，刷新保持。
- 每日研判从设置移回侧栏，成为第四个顶级页面；面包屑、`aria-current`、重渲染分发与方法/按钮行为同步。
- 设置改为全幅两列：左列 204px 分区导航，右列内容最大 820px，两列独立滚动；设置页隐藏顶栏与页脚。

### Changed

- 设置分区减为 6 个（外观 / 启动与托盘 / 快捷键与帮助 / 模型设置 / 数据与缓存 / 关于）。
- 每日研判页使用 `pageHead("每日研判")` + 卡片承载，复用原报告状态/最近报告/按钮逻辑。
- 网页预览模型设置不再展示本机 `ai_config.json` 文案；Key 输入框禁用并说明不保存/不使用 Key，placeholder 与模型下方提示同步网页模式。
- 演示 OpenCode 档案 Base URL 改为真实预设 `https://opencode.ai/zen/go/v1`。

### Fixed

- 网页预览（Edge `file://`）不再把 API Key 明文写入共享的 `file://` localStorage：保存一律写空、视图 `has_key` 恒为 false，历史残留 Key 在读取或下一次写入时清洗。
- 折叠/展开后焦点留在折叠按钮；折叠态图标按钮保留 `aria-label`/`title`。

### Removed

- 设置中的「每日研判」分区与页面内重复实现。
- 旧双列侧栏（48px 日期轨 + 214px 主栏）与 ≤880px 强制折叠规则。

## [1.3.13.4] - 2026-11-24

### Fixed

- 持仓排序第三次点击当前列表头可恢复默认（录入）顺序，`aria-sort` 与箭头同步复位。
- 后台刷新触发的重渲染保留表头/持仓详情按钮焦点，以及表格与详情区域的滚动位置。
- 导入预览勾选/取消「已核对」不再重建整张表，焦点留在当前复选框；新增/更新/跳过/待核对计数即时更新，改字段取消核对时同步刷新。
- 「AI 解读」点击一次即开始生成；换模型重试移到结果区，不再有「先选模型再开始」的阻塞步骤，「设为默认」能力保留。
- Enter 不再触发全屏，改用 F11 切换；弹层打开时 F11 不响应；页脚与「快捷键与帮助」说明一致。
- 侧栏设置齿轮进入上次所在的设置分区（首次默认外观），不再总是跳到外观。
- 详情面板补「持仓市值」与「浮动盈亏（含百分比/金额）」；缺价、缺成本或成本不大于 0 时明确显示「—/不适用」。
- 总览与估值证据的 PE 行新增列名（指数 / PE / 历史分位 / 分位与分档），分档列加宽，「68% · 历史中段」单行显示。
- 总览同屏同一日期最多两处（左侧日期栏 + 顶栏数据日期）；页头徽标只保留档位，市场快照标题不再重复日期。
- 持仓关注空态改为可行动的人话（等待/刷新/去添加持仓），不再出现「不据此断言」等审稿用语。
- 无障碍：搜索计数不再逐字播报，技术观察提示只在内容变化时播报，组合审阅摘要不再通过 live region 朗读；导入预览的删除行按钮补齐可访问名称。

## [1.3.13.3] - 2026-11-24

### Fixed

- 零持仓时「组合审阅」不再一直显示「读取中…」；有持仓时行为不变。
- 每日研判「最近报告」按钮改为在资源管理器中定位该报告文件（越界或不存在时退回打开报告目录）。
- 更新弹层在安装前不再展示「签名有效 / SHA-256 已校验」等既成事实；校验通过后才显示结果。
- 安装过程不再显示伪造百分比，改用不确定进度指示；真实里程碑与完成状态保留。
- 关闭再打开导入界面会恢复上次未提交的预览、计数与 OCR 原图/识别文本；OCR 不再继承文件导入的「日期已知」标记，合并成功后再打开回到空态。
- 研判页渲染异常或额度网络/鉴权/解析失败时，正文只显示简短说明，技术细节默认折叠、可展开复制；额度已用完与暂无额度数据改为明确状态说明，不再显示「读取失败」。
- 行情缺失时，沪深300 价格/涨跌幅、两市成交额、市场温度与量能分位显示「—」，不再显示 0。

## [1.3.13.2] - 2026-11-24

### Changed

- 侧栏日期栏主题快捷按钮只切换显式深色/浅色，不再循环到「跟随系统」；「跟随系统」改回设置 → 外观里选择。系统跟随仍实时生效；从跟随系统点快捷按钮会落到当前实际色的反色。

## [1.3.13.1] - 2026-11-24

### Changed

- 侧栏主题与设置按钮移入左侧日期栏（与日期同一列），改为竖排常驻在日期栏底部；版本号保留在主栏底部。

## [1.3.13] - 2026-11-24

### Added

- 模型设置支持多档案（CC Switch 式主从）：左列档案卡（名称/主机/默认模型/Key 状态/当前徽标），右侧编辑器；新增、编辑、复制、删除、设为当前；新增时可选 7 个公网预设（OpenCode Go / DeepSeek / OpenAI / Moonshot / 智谱 BigModel / 通义 DashScope / 硅基流动，只预填名称与 Base URL）。
- ai_config.json v2：`{version:2, active_id, providers:[…]}`；旧单档案自动迁移为 `id=default` 并保留 Key；损坏文件明确报错不清空；导出视图只有 `has_key`。
- 新命令 `list_ai_providers` / `save_ai_provider` / `delete_ai_provider` / `set_active_ai_provider`；`ai_chat` 与 `fetch_ai_models` 支持 `provider_id`，显式 base/key 仍可覆盖（换 Base URL 时不允许复用旧 Key）。
- 侧栏底部改为常驻图标组：主题三态循环（深色 → 浅色 → 跟随系统，moon/sun/monitor）与设置；保留 title/aria-label。
- `docs/design/page-architecture-1.3.13.md`：页面树、职责、壳层归属、状态表、组件约定、CSS 分层、响应式与迁移映射。

### Changed

- 设置·外观移除主题三选按钮，改为一行说明（主题在侧栏底部图标切换）；密度/动效保留。
- OpenCode 额度卡、AI 解读、研报 AI 与 `--ai-test` 统一使用当前档案。
- 研判页 AI 卡显示「当前档案名称 · 模型」。

### Removed

- 旧 `get_ai_config` / `save_ai_config` 命令与单档案表单。

### Security

- 所有 AI 出站请求继续经 `core::ai_endpoint` 校验（仅公网 http/https）；保存档案时也校验 Base URL。Key 只在后端读写，视图/错误/日志不回显。

## [1.3.12.4] - 2026-11-24

### Changed

- 设置分区「AI 模型与套餐」更名「模型设置」（侧栏、标题、研判页入口与相关文案同步）。
- 模型字段重做：原生 datalist 换成可搜索的模型选择器——输入框右侧箭头打开列表、支持搜索过滤与 ↑/↓/Enter/Esc 键盘操作、点选即填入；「获取模型」成功后自动打开列表，面板内可刷新（交互参考 CC Switch）。

### Security

- AI 出站请求（测试连接 / AI 解读 / 日报生成 / 模型列表）统一做主机校验：只允许公网 http/https，拒绝 localhost、环回、私有与保留地址及纯数字主机变体（SSRF 防护）。

## [1.3.12.3] - 2026-11-24

### Changed

- 撤销独立「AI 工作台」页面：侧栏恢复 总览 / 持仓 / 研判 / 设置 四项。
- 模型与套餐并入 设置 → AI 模型与套餐（模型配置 + 「获取模型」+ 四家额度卡，能力与之前一致）。
- AI 解读迁到研判页底部常驻卡片：显示默认模型、外发内容说明与「打开 AI 解读 / AI 模型与套餐」入口；总览/持仓右上角入口不变。
- 每日研判回到 设置 → 每日研判，并重排布局：状态带（任务开关 + 最近运行 + 历史报告数）→ 最近报告行（日期 · 文件名 + 打开）→ 操作行（立即生成 / 打开报告文件夹）；去掉重复提示与裸路径。
- AI 解读弹层的「检查 AI 设置」改为跳到 设置 → AI 模型与套餐；快捷键说明同步更新入口位置。

## [1.3.12.2] - 2026-11-23

### Changed

- 「每日研判」从设置迁入 AI 工作台（第三个标签：报告状态 / 立即生成 / 打开报告 / 每日任务开关）；设置分区相应减少为 外观 / 启动与托盘 / 快捷键与帮助 / 数据与缓存 / 关于。

## [1.3.12] - 2026-11-23

### Added

- 「AI 工作台」顶级页面：模型与套餐（模型配置 + 「获取模型」拉取 OpenAI 兼容 `/models` 列表（可刷新/手动输入兜底）+ 四家套餐额度卡）与 AI 解读（说明 + 默认模型 + 入口）两个标签；侧栏「AI 额度」入口改为「AI 工作台」。
- AI 解读弹层：可选「本次模型」（来自按 Base URL 缓存的模型列表，预选后发送），结果区可「设为默认」（Key 保留语义不变）；版本守卫全部保持。
- 设置新增「启动与托盘」（关闭行为迁移至此 + 「启动时最小化到托盘」，下次启动生效）与「快捷键与帮助」；外观新增「跟随系统」主题（系统深浅变化即时切换）。
- 「关于」新增「复制诊断信息」（版本/数据目录/缓存/最近运行摘要）与「打开数据目录」；「数据与缓存」新增「打开报告目录」。

### Removed

- 设置页「AI 模型」「AI 额度」两个分区（迁往 AI 工作台）。

## [1.3.7] - 2026-11-23

### Fixed

- Windows 11 原生窗口边框/标题栏颜色随应用深浅色切换：DWM caption、border、text 三处颜色分别取当前主题的 surface、bg、label。
- 修复浅色模式下窗口外框仍是深色、与应用骨白主题不协调的问题。

## [1.3.6] - 2026-11-23

### Changed

- 1.3.5 视觉收尾的补丁版本：页头日期/数量印章、额度卡自适应高度、180ms 状态过渡。
- 为已安装 1.3.5 提供可检查到的后继版本。

## [1.3.5] - 2026-11-23

### Changed

- 市场通书工作台完成收尾：总览改为组合概览 + 市场快照 + 持仓关注 + 市场证据；持仓页改为账簿式表格与数量印章。
- 研判页改为“市场研判 / 研报工作台”双模式；设置与 AI 额度统一为直边面板与 3px 额度条。
- 总览/持仓页头增加数据日期与持仓数量印章；额度卡改为内容高度，不再被同行卡片拉伸。
- 统一 180ms 状态过渡、narrow/wide 断点、浅色骨白主题；品牌图标与 Tauri 图标同步更新。
- 保持 1.3.4 的全部数据、研报、财报与更新逻辑不变。

## [1.3.4] - 2026-11-22

### Changed

- 视觉整合候选版本号；Market Almanac 设计、日期轨、账簿式表格、下划线页签与更新面板统一。
- 旧 1.3.3 包保留；本版本用于可区分地发布同一视觉重构。

## [1.3.3] - 2026-11-22

### Added

- 前端视觉整合为 Market Almanac：日期轨、墨/骨白/朱砂令牌、衬线题名 + 无衬线数据、2px 直边组件、下划线页签、账簿式持仓表。
- 新增 src/redesign.css 作为最后加载的视觉整合层；保留全部现有工作流与术语。
- 980px 单列/横向设置导航，900px 图标轨，760px 窄窗；浅色主题同步为骨白纸面。


- 更新体验重做：发现新版本卡片、版本迁移、更新说明、签名/SHA-256/数据保留状态、更新源详情。
- 分阶段安装：校验安装包 → 准备安装 → 启动助手 → 自动重启；校验阶段显示进度并允许取消。
- 后端 prepare_update 只校验不启动安装；install_update 仍在启动前重新校验。
- 更新完成后的下次启动提示“已更新到 vX”。

### Changed

- 更新入口不再使用系统确认框；更新面板本身承担确认。
- 更新徽标在安装阶段显示校验百分比/准备状态。


## [1.3.2] - 2026-11-22

### Fixed

- 未登记默认旧目录不再仅凭 CangMou.exe 进入跨目录清理；旧品牌路径必须有注册 InstallDir/InstallLocation 证明。
- 报价快照按持仓版本 + 刷新代次隔离 Promise，A 请求不再被 B 接用或清除 B 状态。
- AI 配置读取只返回 configured/base_url/model；Key 留空保存时保留后端旧 Key；旧解读/测试连接由后端回退使用已存配置。
- 新增腾讯不复权日线备源，主源失败时走生产 K 线入口。
- 财报增加 normalized 标志，已归一记录再次导入不重复乘单位；现金利润匹配为倍数；指标独立计算。

### Known gaps

- 个股三表自动来源未接入；真实安装/1.2.30→1.3.2/完整 AI 回包/浦发年报对照 NOT_RUN。
- 腾讯备源来源标签仍沿用新浪口径，未做到逐响应实际来源展示。
- 日报、导出和证据包尚未全部消费同一次报价快照。

## [1.3.1] - 2026-11-22

### Fixed

- 研报证据投影改用 PeAssess.index_code，三指数不再共用 pe:；结构差改为百分点；tech null 不再生成 neutral/available；来源状态按 SourceStatus 字段投影。
- 桌面刷新新增逐代码报价快照，compute_signals 与组合审阅优先消费同一快照。
- 研报工作台构建/生成/解析/导入加入代次，旧结果不再回填新范围。
- 财报指标独立计算，缺营收仍可算负债率；现金利润匹配以倍数展示；报告期/披露日做真实日历校验。
- pending 可信旧版独有文件按 1.2.15/1.2.16 清单保留；旧品牌目录需注册路径证明。

### Known gaps

- Tushare 或其他新增数据源未接入，真实取数 NOT_RUN。
- AI Key 仍由旧设置/解读通道前端传入；新研报命令使用后端配置。
- 真实安装、1.2.30→1.3.1、完整 AI 回包和公开财报原件对照 NOT_RUN。

## [1.3.0] - 2026-11-21

### Added

- 研报工作台：市场/组合/个股三种范围，冻结证据快照（id、结构版本、规则版本、日期、来源、状态、缺口），生成、校验、保存、导出/导入研报与证据包。
- 个股财报首版：JSON/CSV 导入，记录报告期、披露时间、币种、单位、合并/母公司范围、公告链接；计算同比、负债率、现金利润匹配，明确缺字段/负基数/单位冲突。
- 安装恢复：pending 保留首次前代身份，阶段失败 exit 7、提交核验 exit 8；旧品牌目录必须有注册路径，现代目录旧产品文件按可信旧清单保留。

### Fixed

- 现代原位升级不再因 `PreviousShisuiDir==INSTDIR` 获得旧品牌清理权限。
- 运行期安装助手使用 .NET SHA-256 并保留 UTF-8 BOM。
- 报价 single-flight 查找与登记同锁；B2 `not-a-date` 不再冒充日期；A2 清空导入作废旧解析。

### Known gaps

- 同一次桌面刷新的逐代码报价快照尚未统一到总览/组合审阅，仍为 P1。
- AI 受控回包、真实安装、1.2.30→1.3.0 覆盖、真实公开财报对照和策略回测未执行。

## [1.2.19] - 2026-11-19

### Fixed

- 导入：保存期间冻结预览并阻止重选/改预览/清空/关闭；文件解析晚到不得换文件；保存失败解除禁用、保留输入与重试入口（修复 `btnHtml` 未定义）。
- 日期：只有「数据日期/截至/快照日期/持仓日期」等明确快照标签才产生 `as_of`；首次买入日期不再冒充快照日期；完整时间格式校验，拒绝分散数字与尾随垃圾。
- 成本：纯空格成本/份额提示必填；零成本与有限负成本在表单、列表、详情忠实回显，收益率不适用单独说明。
- OCR：「18 1000」等无可靠栏位依据的行保持待确认；基线合成图 510300→510388 记录为已知错码，界面要求逐行人工核对。
- 布局：持仓页按「标题/操作 → 摘要/状态 → 搜索/表格」排序；组合审阅改为一行可展开摘要；添加持仓为主操作；总览改为横向组合摘要。文档同步 DESIGN/UX-CONTRACT/README/规则表。

## [1.2.18] - 2026-11-19

### Fixed

- 持仓版本贯穿：所有现行结论只经 `effectiveSignals`（`signalsRev === holdingsRev`）；AI 配置等待/发送前/返回时统一用 `aiResultAllowed` 校验代次、持仓版本、信号版本与弹层连接。
- 估值：保留最新候选日与冲突；最新共同候选日冲突/无效时当期股债差不可用，较早合法值单列历史参考；PE 同日冲突不被下一日域外值掩盖；PE 下限、派生值有限性与严格日期解析。
- 缓存：强刷策略随请求传递，不再使用全局开关；快照逐数据源记录数据日期、缓存抓取日、回退与来源，页面与日报展示。
- ETF：净值响应先核验基金身份/日期/重复冲突/有限正值再缓存；HTTP 200 错误正文不覆盖好缓存；折溢价按同一合格交易日并在同日过期/未来/极小净值时降级；跟踪误差要求样本≥30、相邻交易日、无分红窗口，周频/分红样本不再输出伪日频年化误差；净值/价格/指数分项降级并各自展示状态。
- 偏好：同一 `app_prefs.json` 的所有写入共用读改写锁；前端晚到响应不得回填旧状态。

## [1.2.17] - 2026-11-19

### Fixed

- 安装器：按安装清单逐文件卸载，只删本安装文件与已空目录；自选目录同名文件冲突预检；旧目录卸载不删当前安装的快捷方式/任务/注册项/运行数据；持仓、设置与报告保留。
- 计划任务：显式区分不存在/查询失败/已存在/迁移成功/失败；查询失败保留任务且不创建覆盖；保留触发器、时间与启用状态；自检覆盖无引号/引号/空格路径、缺 Arguments、已正确与非本程序任务。
- 许可：按 UMD 导出核对 ECharts 5.5.1 与 zrender 5.6.0；收录 ECharts LICENSE/NOTICE、d3 派生许可、zrender BSD-3 正文；按 Windows 目标依赖图生成随包/仅构建清单，识别 license_file/LICENCE/COPYING；归档内实际文件与正文 SHA256 核验。
- 发布：构建/发布统一绝对 dist 与目录边界；构建前固定干净提交，完成后才成对提交安装包与清单（失败回滚）；发布显式绑定预期提交，校验版本/名称/字节数/摘要/内嵌 EXE，拒绝同版本不同哈希覆盖。
- 安装后版本：严格接受 1.2.N / 1.2.N.0，拒绝 -rc、.invalid、第五段、1.2.160.0 等。

## [1.2.15] - 2026-11-18

### Added

- ETF 映射在线核验（1.2.15，完成 1.2.14 登记的人工核验缺口）：9 只登记条目全部经东方财富基金档案「基本概况」页（转载基金合同/招募说明书公开信息）复核「跟踪标的」与费率，`verified=true` 并记录 `verified_at=2026-11-18` 与 `source_url`（fundf10.eastmoney.com/jbgk_<代码>.html）；登记纠正 518880 跟踪标的为「黄金现货 Au99.99（非指数）」；每条新增管理费/托管费/成立来分红史（分红史用于跟踪口径的分红影响标注）。
- ETF 核验指标 `core/etf_metrics.rs`（规则 `shisui-etf-metrics/1`，MR-ETF-02/03）：
  - 折溢价：**同日** ETF 收盘价 / 正式单位净值 − 1；净值公布日与收盘日不同（T+1 发布）时不跨日计算（`NO_COMMON_DATE`）。
  - 跟踪偏离与跟踪误差：净值收益 − 价格指数收益，最近 60 个共同交易日（实验参数）；偏离=区间累计差、误差=日差年化标准差；窗口内基金分红次数如实标注（净值未复权，分红会使偏离含分红影响）；口径注明「指数不含成份股分红」。
  - 新命令 `get_etf_metrics`：净值序列来自东方财富基金档案接口（当日缓存 20MB 上限），价格/指数来自新浪 K 线当日缓存；品类/映射不适用时返回 `not_applicable` 占位并说明原因。
- 持仓详情新增「ETF 核验」块：绑定指数与核验来源（链接+复核日期）、管理/托管费、成立来分红、同日折溢价、近 60 共同日跟踪偏离/年化误差及口径说明；未登记/品类不适用时如实呈现原因码。

### Verified

- 2026-11-18 映射核验记录（fund_code → 跟踪标的，来自基金档案页）：510300→沪深300指数；510500→中证500指数；510880→上证红利指数；159915→创业板指数（价格）；512880→中证全指证券公司指数；588000→上证科创板50成份指数；513100→纳斯达克100指数（跨境）；518880→黄金现货 Au99.99（商品，非指数）；511260→上证10年期国债指数（债券）。

## [1.2.14] - 2026-11-18

### Added

- ETF→标的指数映射注册表 `core/etf_registry.rs`（规则版本 `shisui-etf-registry/1`，规则 MR-ETF-01）：以交易所+基金代码为键，登记类型/来源（基金合同/招募说明书「跟踪标的」条款）/登记日期/有效期；**不按基金名称或涨跌猜指数**。初始登记一律 `verified=false`（待核验：需复核基金法律文件原文后置 true）；未登记/未核验 → 基金估值未知，不得套用沪深300，行情照常展示；债券/商品/跨境/杠杆品类 → 估值证据 `not_applicable`。
- 组合审阅 `core/portfolio.rs`（规则 `shisui-portfolio-review/1`）：同指数暴露聚合只纳入「已核验 + 有报价」持仓；覆盖分母＝有有效报价的已记录持仓市值（缺价显示部分覆盖，不外推家庭配置）；**研究优先状态**＝标的已核验 + 估值证据有效 + 关键风险有覆盖 + 资金纪律已确认，四者齐备才成立，短期涨跌不能单独切换状态，未达成时逐条给出复核项（含事件类证据未接入的缺口）。
- 资金纪律本地确认（app_prefs 扩展 + `get/save_discipline` 命令）：余钱/不杠杆/能理解标的/风险预算四项由用户逐项本地确认（已确认/明确否/未确认三态），保存在本机 `app_prefs.json`；不读取银行账户、不推断现金。
- 新命令 `get_portfolio_review`（报价走当日缓存 K 线；估值证据有效性由后端 PE 评估决定）；持仓页新增「组合审阅」卡（同指数暴露/覆盖分母/研究优先状态与复核项）；研判页新增「资金纪律确认」卡（可切换确认状态）；日报「组合汇总」后新增「组合覆盖与研究优先」小节。

## [1.2.13] - 2026-11-18

### Added

- 价值研判模块 `core/valuation.rs`（规则版本 `shisui-market-review/1`）：以固定时点快照输入，输出规则版本、评估日、观察对象、事实数值、状态（available/stale/missing/insufficient_sample/not_applicable）、原因码与来源；真零与缺失分开；桌面 UI、`--report` 日报与 AI 摘要共用同一份 `MarketReview`，前端只展示不复算市场结论。
- 规则登记表 `docs/rules/market-review-rules.md`：每条规则登记来源分类（原书页码 / ETF 代理 / 拾穗实验参数）、适用资产、字段口径、窗口参数、缺失行为与验收用例。
- PE 分位按指数各算各的（沪深300/中证500/上证50）：同指数同口径的有限正 PE；近 5 个自然年窗口、只用评估日前可得历史、样本 ≥500；并列按「低于 + 0.5×等于」计；≤30% 历史低位、≥70% 历史高位、中间历史中段；展示实际窗口与样本数；样本不足或过期不出分档；点位分位只作价格背景。
- 股息率差与盈利收益率差独立输出：同标的、同币种、同口径、同一有效日期（最近共同日期并标注）；历史不足只给数值不给分位；PE=10、股息率 3.0%、国债 2.5% → +0.5 / +7.5 个百分点（验收用例）。
- 技术指标迁移为「技术观察」（`signals::technical_observations`）：MA20/60、20 日动量、RSI(14)、60 日回撤保留为事实观察，移除加仓/减仓结论、评分与固定百分比；汇总语气仅描述（偏强/偏弱/中性）。
- 估值与情绪并存冲突记录：两条事实都保留，互不改写（冰点×高位、偏热×低位反例入测试）。

### Changed

- 总览「研判依据」改为「市场证据」：徽标只由情绪与量能组成，摘要/观察/冲突/PE 证据全部来自后端模块；持仓页「信号均分」改为「技术观察覆盖」；研判页「条件清单」改为「观察清单」（含状态与原因码），「历史顶底」更名「历史案例」并标注为案例资料。
- 持仓详情展示技术观察（label + 依据）与技术语气；日报结构改为「市场观察（规则版本）/ 市场快照 / 估值证据（含窗口样本状态原因码）/ 杠杆资金 / 技术观察 / 纪律清单」。
- AI 解读：只接收同一批结构化证据与缺口，系统提示禁止新增规则/数据、加减仓建议、仓位百分比与点位预测；AI 未配置时本地规则回退为事实摘要，完整可用。

## [1.2.12] - 2026-11-18

### Added

- 信号竞态守卫抽为共享模块（D7/X9）：新增 `src/view-guard.js`（纯函数、无 DOM），`computeSignals` 改用 `createRevisionGate`（请求绑定 代次+持仓版本）；新增 `tests/view-guard.test.js`（7 条，含「A(510300)→改持仓→B(510500) 先返回、A 后返回/失败」的生产模块重放），本地测试脚本与 CI 加入语法与测试。
- 详情右侧非模态面板（D4）：内容视口 ≥1280px 时点击持仓行在列表右侧停靠打开详情（保留列表上下文、列表仍可操作），窄窗口回落为模态 sheet；详情正文与 sheet 共用同一渲染函数；Esc 优先级「弹层 > 详情面板 > 全屏」，关闭后焦点归还触发行；离开持仓页自动收起。
- 导入大工作面（D4）：导入弹层加宽（≤1080px），OCR 模式下「识别结果预览」与「原图 + 识别文本」宽屏并排、窄屏堆叠；文件模式单列。
- 设计文档随代码更新：DESIGN.md 补充详情面板与导入大工作面；UX-CONTRACT 更新弹层/面板契约与已知边界。

## [1.2.11] - 2026-11-18

### Added

- 设计系统落档：根目录 `DESIGN.md`（令牌、排版、布局模式、比例规则）与 `UX-CONTRACT.md`（组件归属、状态契约、键盘与无障碍行为），内容对应当前实现。
- 设计令牌（D1）：`styles.css` 统一持有间距 4/8/12/16/24/32、页面标题 24px（≥1600px 26px）、控件圆角 8px、涨跌语义别名 `--up/--down`；移除 styles/layout 两处相互冲突的标题字号与 48px 大屏覆写，标题层级单一来源。
- 全局涨跌语义色（F7）：`.pos/.neg` 全局生效（红涨绿跌），此前只有个别组件有颜色规则；涨跌值同时带 `+/-` 符号。
- 总览重排（D2）：阅读主线改为「数据日期 → 组合概览（市值/可计算浮盈/信号覆盖/仓位参考）→ 需要关注的持仓（数据失败 > 行情过期 > ±2 分强信号，封顶 6 条）→ 市场快照与风险 → 研判依据（结论 + PE 锚 + 底/顶计数）→ 口径说明脚注」；不做虚构净值曲线与总资产仓位。
- 持仓页稳定工具栏（D3）：信号失败/计算中/过期提示合并进固定占位的状态区（`.hold-notes`），加载、错误与无结果切换不再引起布局跳动。
- 可访问性（D6）：持仓表单错误字段 `aria-invalid` + `aria-describedby` 关联；结构分化涨跌条以 ±3% 为满幅基准修正比例（此前 3% 只显示 1% 宽度）。

## [1.2.10] - 2026-11-18

### Added

- 第三方许可证资料随包提供（C1）：`licenses\` 目录收录 Apache-2.0 / MIT / BSD-3-Clause / MPL-2.0 / Zlib / ONNX Runtime LICENSE 与 ThirdPartyNotices / ECharts NOTICE 完整正文；构建时把进入产物的每个 Rust crate 的 LICENSE/COPYRIGHT/NOTICE 原文从 registry checkout 复制为 `licenses\crates\<crate>-<version>\`，并生成 `CARGO-DEPENDENCIES.txt` 全量清单；任何 crate 缺源码目录即构建失败。
- 安装器主程序组件设为不可取消（C2），避免其他组件指向未安装的程序。
- 升级且安装目录变化时迁移「Shisui Daily Report」计划任务（C3）：只改程序路径与参数，保留 XML 里的启用/禁用状态与时间设置，不重新创建、不产生重复任务；迁移脚本 `installer/task_migrate.ps1` 独立可语法检查。
- 发布脚本校验安装器与 payload 主程序的 FileVersion 与 Cargo 版本一致（C5），旧包改名或版本元数据损坏会被拒绝。
- 更新助手对安装包做受控暂存（C6）：先复制为临时目录随机副本，哈希直接从副本字节计算，不一致拒绝执行；安装期间以只读共享持有副本句柄，拒绝写入；威胁模型如实声明同用户主动攻击者不在覆盖范围。
- 安装后版本比对改为规范化四段数字比较（C5）：`1.2.8.0` 通过，`1.2.80.0` / `1.2.7.0` / `1.2.8.1` 拒绝；比对片段与行为测试共用同一份文本。
- 构建脚本支持 `-DistDir` 与 `-FailStage`（prereq/cargo/nsis）测试钩子，并输出安装器/payload 版本与许可证统计。

### Changed

- 构建失败不再删除任何历史安装包（C4）：失败路径只清理 `*.building.exe` 与本次 staging；递归删除前校验目标路径必须位于 dist 目录内。
- README / 随包说明 / 安装器欢迎页统一隐私与功能说明（C7）：区分本机保存与主动触发的外发（AI 解读、AI 额度、更新），明确缓存刷新与全部清空的区别、数据日期与失败提示行为。
- `UPDATE_SIGNING.md` 补充：校验与执行之间时间窗的分析与缓解、清单 Ed25519 验签与 Authenticode 代码签名的区别、生产公钥不变与测试链隔离说明。

## [1.2.9] - 2026-11-18

### Changed

- 「⟳ 刷新」与「清空全部缓存」分离：刷新只重抓当日数据，历史日期缓存全部保留；设置里的清缓存仍是显式的全量清空（含确认文案）。
- 缓存回退更可靠：抓取失败时按日期从新到旧逐个尝试旧缓存，最新缓存损坏也能继续找更早的有效候选；缓存写入改为原子替换，失败不破坏已有文件；回退日期在数据源说明中如实标注（不再静默伪装成当日数据）。
- 每日报告生成改为只清当日缓存（不再先毁掉全部回退数据）；报告与 latest.md 均为原子写入，latest.md 写失败会记录原因并在「每日研判」状态里显示，不再完全静默。
- AI 配置区分「不存在」与「损坏」：损坏时报错并提示可重新填写保存，不再静默回退为空配置；保存改为原子写入。
- 状态文件（app_prefs / window_state / 更新结果 / last_run / last_error）统一走通用原子写入。
- 文件解析、检查更新（含安装包哈希）、启动更新、计划任务开关等阻塞型工作移入 spawn_blocking；更新与计划任务增加进行中标记，防止重复提交。

### Fixed

- 原生窗口 X 统一走「先草稿保护、再执行退出/托盘/询问」协议：弹层有未保存内容时先确认，取消后窗口、草稿与焦点保持原状；「记住退出方式」不再被当作允许静默丢弃草稿；前端不可达时退回旧行为避免窗口关不掉。
- AI 解读弹层使用请求代次与节点有效性校验：关闭或切换弹层后，旧配置请求/旧 AI 调用不再回填新弹层，也不再发起新调用。
- 窗口恢复的「可见」标准收紧为「可操作」：可见宽度 ≥ 220px、高度 ≥ 90px 或交集 ≥ 窗口 1/4，覆盖负坐标、副屏断开与任务栏工作区；只剩边缘一条缝时改居中。
- OCR 图片解码前检查文件大小（≤50MB）、单边（≤20000px）与像素总量（≤40MP），超限可解释拒绝，避免解码阶段一次性分配数百 MB；一次坏输入后下一次识别仍可工作。
- OCR 阅读排序改为「先明确分行、再行内按 x」：修复旧比较器在错位行上的传递性缺陷（审查反例已入测试）。

## [1.2.8] - 2026-11-18

### Added

- 新增 `research-model.js` 前端领域模型，并补充研判分档、条件计数、组合统计与仓位参考的 Node 测试。
- 本地测试与 CI 增加 Rust clippy 检查，当前以 `-D warnings` 作为门禁。
- 持仓文件导入解析重写：分隔符由表头行统一确定（制表符 / 逗号 / 分号），支持 CSV 引号、`""` 转义与字段内逗号；坏行（列数不符、代码/份额无效、合计行）给出可读的跳过原因。
- 成本列明确区分「成本价」与「成本金额」：两者并存时取成本价；只有成本金额时按 金额/份额 换算单价；表头只写「成本」等含义不明列名时明确报错并给出映射提示。
- 导入预览显示数据日期与文件修改时间：文件内容没有明确日期时显示「数据日期未知」，文件修改时间单独标注，不再冒充数据截至日期。
- OCR 预览无法确信识别的成本/份额显示为「待确认」空输入，需补全后才能合并；合并不再用猜测值或 0 覆盖已有持仓。
- 持仓新增、编辑、删除、导入共用串行提交队列：每个操作基于最新持仓执行并按序落盘，避免旧快照互相覆盖；保存失败保留弹层输入。
- 信号计算请求绑定持仓版本：旧请求的结果不再覆盖新版本数据，持仓变化、计算中与部分失败状态在页面可见。
- OCR 新增合成图片真实推理测试（检测+识别全流程），并补整数成本、多价格候选、百分比 token 等回归。

### Fixed

- 持仓文件解析不再逐行猜测分隔符，同一文件的数据行不会各自按不同分隔符拆分。
- 信号计算：空代码/无效持仓逐行返回错误结果，不再因下标越界让整批信号消失；线程异常按错误返回，不再伪装成空成功。
- 编辑持仓时成本/份额输入保留原始精度，不再因打开表单四舍五入丢小数位；表单空成本不再静默保存为 0。
- 研判与每日报告：PE 缺失时点位分位只作参考信息，不再冒充估值条件通过；估值未知时结论不再断言「整体估值中性」；股息率低于国债时如实说明「配置价值偏弱」。
- AI 解读输入中点位分位与 PE 分位分开命名，避免误读为同一口径。

## [1.2.7] - 2026-11-18

### Added

- 持仓表新增名称/代码搜索，以及现价、成本、浮盈、20 日、信号列排序。
- 持仓表表头吸顶，并在行内显示持仓来源与数据截至时间。
- 导入预览显示与实际合并逻辑一致的「新增 / 更新 / 跳过」计数。
- OCR 解析支持摊薄成本为负；新增单行 OCR 与负成本回归测试。

### Changed

- 每日行情抓取按硬失败/软失败分组并行执行；持仓信号分批并行；AI 额度卡片并行请求。
- `ai_config` 相关日期解析改用 chrono；行情当日缓存按本地日期翻新。
- 文件选择对话框移出异步命令上下文，避免阻塞 IPC。
- 数据响应体上限 20MB，AI 额度响应体上限 5MB；超限明确报错。
- 随包 README 更新为窗口模式、Enter/Esc 快捷键、文件优先导入、托盘与单实例说明。
- 清理旧顶栏、指标卡、估值列表、风险卡、信号卡、组合概览、状态栏等无引用 CSS。

### Fixed

- OCR 合并更新已有持仓时，保留既有 `source` / `as_of`，同时继续透传未知字段。
- `publish_update.ps1` 只接受与 Cargo.toml 当前版本一致的安装包；多个候选包时拒绝发布。

## [1.2.6] - 2026-11-18

### Added

- 券商持仓文件导入：
  - 优先支持同花顺等导出的制表符文本伪 `.xls`。
  - 按内容嗅探，拒绝 ZIP / 二进制 Excel 格式并给出明确提示。
  - 支持 UTF-8、UTF-16 BOM、GB18030 解码。
  - 按表头映射证券代码、证券名称、成本价、股票余额；无股票余额时用可用余额兜底。
  - 保留前导零，支持负成本，跳过合计行、零持仓和无效代码。
  - 写入 `source` / `as_of`，详情页显示来源与截至时间。
- 本地一键测试脚本 `scripts/test.ps1`。
- GitHub Actions CI，用于版本一致性、Rust 测试、前端语法与持仓模型测试。

### Changed

- 持仓图与指数图 tooltip 显示全部序列；指数图增加图例。
- AI 空信号从 `alert()` 改为应用内提示弹层。
- 首次启动没有保存主题时跟随系统深浅色。
- 正文字体优先使用 `Segoe UI Variable Text`。
- 移除未使用的前端图表集合。

## [1.2.5] - 2026-11-18

### Added

- 系统托盘：
  - 左键打开主窗口。
  - 右键菜单提供「打开拾穗 / 退出程序」。
- 单实例保护：第二实例自动退出，并把已有窗口带回前台。
- 关闭行为设置：
  - 首次点 X 询问「退出程序 / 最小化到托盘 / 取消」。
  - 选择保存到 `app_prefs.json`。
  - 可在「设置 → 关于」改为每次询问、退出程序或最小化到托盘。

## [1.2.4] - 2026-11-18

### Fixed

- 修复“发现新版本但实际未更新”的问题：
  - 更新过程改为独立 PowerShell 助手执行。
  - 主程序保存窗口状态后主动退出，避免安装器误杀更新链。
  - NSIS 静默安装不再使用会连坐更新助手/安装器的 `/T`。
  - 安装后校验目标 exe 版本，成功才重启。
  - 更新结果与日志写入 `update_result.json` / `update.log`。

### Changed

- 更新入口改为启动自动检查、顶栏“更新 vX”角标与更新弹层。
- 更新弹层显示版本说明、安装进度与失败结果。

## [1.2.3] - 2026-11-17

### Added

- Ed25519 签名更新清单：
  - 应用内置公钥。
  - 检查与安装前均验签，失败拒绝更新。
  - 私钥保存在仓库外。
- 窗口几何记忆与窗口化默认尺寸。
- 原生标题栏跟随应用深浅色主题。
- 更细的可访问性与键盘语义：ARIA 角色、导航当前态、弹层焦点管理、live region、焦点环等。
- 行情刷新失败后的持久错误提示与重试入口。

### Fixed

- OCR 引擎进程级复用，连续识别不再重复初始化。
- AI 配置安全边界：非 OpenCode 配置不会把 Key 发送给 OpenCode 额度接口。
- 两市成交额只统计“上证指数 + 深证成指”，避免重复计数。
- 持仓文件原子写入、备份与损坏文件拒绝覆盖。
- 两融空数据、报告失败状态、组合盈亏与信号错误展示等问题。
- 数据展示补充 as-of 日期，避免用 0 或 50% 伪造缺失值。
- RSI 阈值口径统一，风险提示与免责声明补全。
- 安装器升级检测、任务保留、WebView2/VC++ 运行库检查等问题。
- CSP 与 assetProtocol scope 收窄，OCR 预览图只访问受控目录。
- Esc 优先级、Enter 全屏入口、F11 移除与窗口状态持久化。

## [1.2.2] - 2026-11-16

### Changed

- 作为 Tauri 桌面版基线进入仓库。
- 清理未使用的 OCR 分类模型与 Python 时代的旧方案文档。
