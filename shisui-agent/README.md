# 拾穗独立投顾 Agent 能力包（`shisui-agent`）

本目录是拾穗（Shisui）完全解耦的独立投顾 Agent 能力层，随拾穗桌面安装包自动部署至安装目录 `agent/`，并支持用户数据目录 `%APPDATA%\ashare-quant\agent\` 热覆盖与独立演进——修改本目录中的技能、风格与分析方法论**无需重新编译或重装拾穗桌面端**。

## 双向调用架构（参考 Open Design）

1. **桌面端一键委托（默认 OpenCode）**：
   在拾穗桌面端「每日研判」点击「生成深度研报」，拾穗通过轻量 CLI 适配器默认调起 `opencode`，自动挂载随包自带的本地 MCP Server（`shisui-cli.exe mcp`）与本目录的技能规范；生成完毕后直接在拾穗内以书刊排版阅读。
2. **外部宿主直接对话（CLI / 独立 Agent 自由深挖）**：
   在你常用的专业 Agent 宿主（OpenCode / Claude Code / Codex / DSH / Antigravity 等）中挂载同一个 `shisui-cli.exe mcp`，即可实时读取拾穗脱敏持仓、客观底账、估值罗盘、投资者画像与历史研报，进行多轮私人证券分析师对话，并可通过 `shisui_save_daily_report` 将成品深度研报安全回写到拾穗的 `reports/` 目录。

## MCP 工具清单（由 `shisui-cli.exe mcp` 提供）

| 工具名 | 权限 | 用途 |
|---|---|---|
| `shisui_get_full_context` | 只读 | 一次性批量读取脱敏持仓、客观市场快照、既有算法辅助参考、投资者画像与近 5 期历史摘要（推荐优先调用） |
| `shisui_get_portfolio` | 只读 | 读取脱敏持仓权重、盈亏率与集中度（默认隐藏绝对金额，严格遵守隐私开关） |
| `shisui_get_market_facts` | 只读 | 读取核心行情日、宽基涨跌、成交额、10Y 国债、两融与市场广度 |
| `shisui_get_legacy_signals` | 只读 | 读取拾穗内置旧算法参考读数（标注 `advisory_only: true`，可质疑或推翻） |
| `shisui_get_investor_profile` | 只读 | 读取投资者画像、隐私边界开关、所选顾问风格与全部可用风格列表 |
| `shisui_get_history_briefs` | 只读 | 读取近 5 期历史研报摘要与 4 项投资纪律承诺 |
| `shisui_list_reports` | 只读 | 列出拾穗本地已归档的每日研判报告列表 |
| `shisui_read_report` | 只读 | 读取指定日期（或最新一期）完整研报与客观底账 |
| `shisui_save_daily_report` | 受控写回 | 校验日期并保留当日客观底账锚点后，原子回写深度研报到 `reports/report_YYYYMMDD.md` |

## 快速接入外部宿主

在终端运行以下命令即可打印对应宿主的开箱配置（默认安装目录为 `%LOCALAPPDATA%\Programs\Shisui`，也可在「设置 → Agent 引擎与画像」直接一键复制）：

```powershell
& "$env:LOCALAPPDATA\Programs\Shisui\shisui-cli.exe" mcp-config --host opencode
& "$env:LOCALAPPDATA\Programs\Shisui\shisui-cli.exe" mcp-config --host claude
& "$env:LOCALAPPDATA\Programs\Shisui\shisui-cli.exe" mcp-config --host generic
```

## 目录结构

```text
shisui-agent/
├── README.md
├── skills/
│   ├── daily-report/SKILL.md     # 每日深度研报工作流（含回写规范）
│   ├── blindspot-audit/SKILL.md  # 持仓盲区与反方视角体检工作流
│   └── advisor-chat/SKILL.md     # 私人证券分析师多轮对话规范
└── styles/
    ├── lidaxiao-value.md         # 李大霄书籍稳健价值风（默认）
    ├── beginner-mentor.md        # 新手白话启蒙风
    ├── balanced-defense.md       # 均衡防守与配置风
    └── macro-cycle.md            # 宏观政策与景气追踪风
```
