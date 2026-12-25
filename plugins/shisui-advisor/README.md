# shisui-advisor 插件

拾穗（Shisui）独立只读投顾插件，供 OpenCode（默认推荐，强制只读沙箱）及其他支持只读工具扩展的 CLI Agent 挂载使用。

## 设计原则
- **零写盘、零命令执行**：只读取 `SHISUI_ADVISOR_CONTEXT_FILE` 指向的隔离只读 `context.json`（上限 2 MiB），绝不直接访问 `shisui.db` 或 `holdings.json`。
- **5 个只读工具**：`shisui_get_portfolio`、`shisui_get_market_facts`、`shisui_get_legacy_signals`（带 `advisory_only: true` 标记）、`shisui_get_history_briefs`、`shisui_get_investor_profile`。
- **4 套内置风格包**：`styles/lidaxiao-value.md`（默认）、`styles/beginner-mentor.md`、`styles/balanced-defense.md`、`styles/macro-cycle.md`。

## 许可证
MIT License（仅用于辅助研究与投资教育参考，不构成投资建议）。
