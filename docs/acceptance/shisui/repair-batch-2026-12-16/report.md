# 拾穗修复批（2026-12-16）验收记录

> 状态：进行中；本文件随各修复项提交追加。只记录本轮实际执行并有输出的检查；未执行项明确标 NOT_RUN。

## DATA-05：v1 → v2 迁移隔离演练（2026-12-16）

**环境与边界**
- 新程序：`src-tauri/target/debug/shisui.exe`（由 `scripts/test.ps1 -Smoke` 构建，包含当前 DATA-05 工作树改动）。
- 旧程序：从 `dist/Shisui-Setup-1.5.0.1.exe` 解出的 `Shisui.exe`；`--version-info` 输出 `1.5.0.1`（文件版本资源 `1.5.0`）。
- 隔离目录：`target/manual-migration/`（被 `.gitignore` 忽略）。**未对真实 `%APPDATA%\ashare-quant\shisui.db` 执行迁移或写入。**

**真实库副本**
- 只读检查原库：1,875,968 B、`schema_migrations=[1]`、`integrity_check=ok`、`stock_financials` 主键三列 `(stock_code, period_end, report_type)`、0 行、`sync_watermark` 15 行。
- 复制 `shisui.db`（及当时的 `-wal`/`-shm`，`-wal` 为 0 B）到 `target/manual-migration/data-new/`。
- 仅在副本中用 Python sqlite3 加入 5 行旧格式测试财报，覆盖迁移分支：两个报告期各有 `annual`/`年报`、`q3`/`三季报` 不同披露版本，以及 1 条 `disclosed_at == period_end` 的旧回填行。该 5 行不是真实用户数据。

**新程序迁移结果**
- 以 `shisui.exe --serve --data-dir <隔离目录> --web-dir src --port 0` 打开副本，输出 `SHISUI_SERVE_READY`（隔离端口）后停止进程；这是新程序的 `maybe_seed_db_at → ShisuiDb::open_at → migrate` 路径。
- 只读检查副本：`schema_migrations=[1,2]`、`PRAGMA integrity_check=ok`、主键 `[stock_code, period_end]`、`sync_watermark=15`。
- `stock_financials` 剩 3 行：`2023-12-31 | annual | "" | 300.0`、`2024-12-31 | annual | 2025-04-10 | 110.0`、`2025-09-30 | q3 | 2025-10-30 | 210.0`。
- 备份 `shisui.db.pre-v2.bak` 存在（1,826,816 B）；只读检查备份：`schema_migrations=[1]`、旧三列主键、5 行、`integrity_check=ok`。

**旧版 1.5.0.1 兼容与回滚**
- 旧 1.5.0.1 `Shisui.exe --serve` 在已迁移的 v2 副本上成功输出 `SHISUI_SERVE_READY`（可打开/读取；未进行 UI 交互）。
- 在已迁移副本上直接执行旧版 `ON CONFLICT(stock_code, period_end, report_type)` 的 UPSERT SQL（模拟旧二进制写路径，serve 不暴露 `save_financial_report`），SQLite 返回 `ON CONFLICT clause does not match any PRIMARY KEY or UNIQUE constraint`；回滚事务后行数仍为 3。
- 按文档步骤回滚：停止进程，删除副本 `shisui.db`/`shisui.db-wal`/`shisui.db-shm`，用 `shisui.db.pre-v2.bak` 覆盖 `shisui.db`。只读检查恢复为 `schema_migrations=[1]`、旧三列主键、5 行、`integrity_check=ok`。

**未覆盖 / NOT_RUN**
- 真实用户 `%APPDATA%` 库尚未用新版本直接打开；真实用户库 `stock_financials` 目前为 0 行。
- 旧版二进制经由 UI/命令写 `stock_financials` 的路径未通过桌面壳执行；上条为等价 SQL 的写入拒绝验证。
- 桌面壳/安装器/真实在线数据源与发布链保持 NOT_RUN（本轮后续项另计）。
