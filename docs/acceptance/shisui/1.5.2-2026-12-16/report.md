# v1.5.2 发布验收记录（1.5.x 小版本，不占用 1.6.0）

- 日期：2026-12-16（Asia/Shanghai）
- 发布版本：**1.5.2**（Cargo/tauri `1.5.2`；`installer/version.4th=0`；安装器/PE 四段 `1.5.2.0`；包 `Shisui-Setup-1.5.2.exe`；tag `v1.5.2`）。
- 路线图声明：本次为 **1.5.x 小版本（patch）**，不占用/不宣称完成原 `1.6.0` 路线图（沪深300 完整域、历史成分官方源、全量自动化等仍未完成，PLAN §8 保持未勾选）。
- 状态：发布准备与发布前迁移演练已完成；构建/发布/CI 最终结果见文末（发布后回填）。

## 1. 发布前保险：真实库只读复制 + 隔离 v2→v3 迁移演练

- 真实数据目录：`%APPDATA%\ashare-quant`；源库 `shisui.db`（2,306,048 B，SHA-256 `65d4fb26305f51af21e78add4836e88a6a92e23fd61b93c14e9dc0fb90fa633a`）。演练全程未以写方式打开真实库，未对真实目录运行迁移；仅复制到 `target/release-1.5.2/migration-drill/shisui.db`。
- 演练使用实现完成后的新代码二进制（`src-tauri/target/debug/shisui.exe`，AGENTS 中当前代码）在隔离 `--data-dir target/release-1.5.2/migration-drill` 上以 `--sync-research --sources drill-noop --as-of 2026-12-16` 打开数据库触发迁移；`drill-noop` 为未知来源，不发起任何网络请求，仅作为打开/迁移触发器；命令退出码 1 对应 `UNKNOWN_RESEARCH_SOURCE` 报告，不是迁移失败。
- **迁移前（副本只读检查）**：`PRAGMA integrity_check = ok`；`schema_migrations = [1 @ 2026-12-14T18:23:53+08:00, 2 @ 2026-12-16T14:33:50+08:00]`；表：`etf_daily_nav` 7232、`index_daily` 8097、`index_valuation` 535、`macro_series` 1724、`stock_financials` 0、`portfolio_ledger` 0、`sync_watermark` 17（`schema_migrations` 2、`sqlite_sequence` 0）。
- **迁移后**：`integrity_check = ok`；`schema_migrations = [1, 2, 3 @ 2026-12-16T20:56:15+08:00]`；既有表行数全部保持与上相同（无丢失）；新表 `stock_financials_versions`、`index_constituents`、`index_weights`、`etf_share_daily`、`stock_daily_adj`、`index_breadth_daily`、`announcements` 均为 0 行（与源库空 `stock_financials` 相符）。
- **备份生成**：`target/release-1.5.2/migration-drill/shisui.db.pre-v3.bak`，2,240,512 B，SHA-256 `67bd88d6c24421dd0602b069c4e554022eccd73ee8a355925ea8befd20c77119`；独立只读校验 `integrity_check = ok`，`schema_migrations=[1,2]`。
- **回滚验证**：将 `shisui.db.pre-v3.bak` 复制到 `target/release-1.5.2/rollback-drill/shisui.db` 并只读校验，`integrity_check=ok`、`schema_migrations=[1,2]`、SHA-256 与备份一致；回退步骤：停应用/`--serve` → 用 `shisui.db.pre-v3.bak` 恢复 `shisui.db`（停库后复制，WAL/SHM 按 SQLite 约定处理）→ v2 程序打开。v3 前被 v2 覆盖的旧修订版本不可恢复，v3 起点前的 `knowledge_cutoff` 查询显式 `PIT_PARTIAL_RESTATEMENTS_BEFORE_V3`。
- **源库未触碰证明**：演练前后源 SHA-256 均为 `65d4fb26305f51af21e78add4836e88a6a92e23fd61b93c14e9dc0fb90fa633a`（`SOURCE_UNCHANGED=True`）。
- 原始检查 JSON 存档：`target/release-1.5.2/{before,after,backup,rollback}.json`（工作区忽略目录）。

## 2. 发布准备核对

- 版本：`Cargo.toml` / `tauri.conf.json` / `Cargo.lock` 根包 `1.5.2`；`installer/version.4th` 保持 `0`；`setup.nsi` 回退值 `PRODUCT_VERSION="1.5.2"`、`PRODUCT_VERSION4="1.5.2.0"`、`PRODUCT_VERSION_FULL="1.5.2"`；`installer/check_versions.ps1` 通过。
- `scripts/test.ps1 -Smoke`（发布准备提交前）：`TEST_OK`/`SMOKE_OK`、`VERSION_INFO_OK 1.5.2`、`NO_HIDDEN_POWERSHELL_OK`、7 个安装器自检 OK、Rust 535 + helper 6 = 541 passed / 1 ignored；Node 10 套件 / 195 项。日志：`target/release-1.5.2/smoke-prep.log`。
- CHANGELOG：`[Unreleased]` 已转为 `## [1.5.2] - 2026-12-16` 面向用户的 Added/Changed/Fixed 与已知边界；未宣称 1.6.0。PLAN §0 记录 1.5.2 发布目标；§7.3 明确原 1.6.0 路线图未完成；§8 清单保持全部 `[ ]`；§13 新增前序版本欠账核对（上证50 研究卡未交付、§8 11 项未勾、历史 NOT_RUN 未清、P2/P3 未收口、recover 分支未评审、T4 待后续/T6 不排期）。

## 3. 历史 NOT_RUN 与欠账（未勾销，继续保留）

- 原 §6/§7.2 的 1.5.0「上证50 研究卡」未交付（1.5.0 实为投资内核 v2）；PLAN §8 对应项仍为 `[ ]`。
- §8 防遗忘清单 11 项全部 `[ ]`（2.0 研究 spike、1.4.0 罗盘回测报告、1.5.0 上证50 卡、1.6.0 条目、1.7.0、1.8.0、2.0.0、术语表、决策日志导出/复盘提醒、数据健康页在罗盘页可见、暂不做清单）。
- 历史验收 NOT_RUN：s7-s9（第二 Windows 用户/真实 NSIS/UAC/桌面壳/真实在线源等）；repair-batch（真实 UI 三入口点击等）；native-update-chain（真实 `/S` 与 `/UPDATEVIEW` 逐步证据、原位升级卸载、首次旧版转换具体证据、SmartScreen、降级演练）；render-boundary（真实 Tauri/WebView2、真实 OS IME、真实 `--serve` 交互、多标签页落盘）；研究数据增量（全量 300 股联机广度、真实用户库 v2→v3 迁移（本次仅隔离副本演练）、真实 16:10 任务等）。
- 数据层 2.0 §2 的 P2/P3 未正式收口验收；`recover/qoder-floating-ui` 分支仍未评审未合并；T4 待后续；T6 不排期。本轮不补做欠账。

## 4. 发布结果（待发布后回填）

- 构建、push/CI、本地更新源签名、tag/GitHub Release、下载复算与发布提交记录将在发布完成后补入本节。
