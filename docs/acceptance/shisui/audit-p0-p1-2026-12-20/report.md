# 全面审查 P0+P1 修复批验收记录（2026-12-20）

## 1. 基线与发布边界

- 仓库：`D:\Desktop\code\just a demo\ashare-quant-tauri`
- 基线提交：`83493bbc960f918b5f30e07c99b65ec7137d7042`（`origin/main = eff7716da55536eb9a086119de301249cee78982`）
- 版本：`1.5.2`（`installer/version.4th = 0`，安装器/PE 四段 `1.5.2.0`）；本批**不改版本号、`src-tauri/Cargo.toml`、`src-tauri/Cargo.lock`**
- 远端与发布状态：**全部为本地提交，未 push、未执行 `publish_update.ps1`、未建 tag / GitHub Release**；真实安装版与真实 `%APPDATA%\ashare-quant` 未触碰

## 2. 提交拆分（23 项 P0+P1）

| 提交 | 说明 | 覆盖范围 |
| --- | --- | --- |
| `6bb87dc` | `fix(security): harden data-dir isolation, pack path bounds, and update/serve guards` | `P1-01`、`P1-03` 及相关安全防护（数据目录隔离、Pack 路径边界、更新包越界、AI 端点/请求头收敛、预览体积限制、`schtasks` 绝对路径、`dev_ocr_test` debug-only） |
| `f3e8ec2` | `fix(installer): harden setup helper, version checks, release scripts, and hidden-ps guard` | `P1-02`、`P1-04`、`P1-05`、`P1-22`（`system32_exe`、`prune-obsolete` 与自检 #18、`conflict_check.rs` 现代升级白名单、`version.4th` 与 BOM 校验、`--version-info` 复核、`check_no_hidden_powershell.ps1` 递归/状态机/UTF-16LE 扫描、CI 显式 `-ExePath`） |
| `bd45c75` | `fix(data): preserve sqlite fallback stale flag, kline headroom, cross-year calendar, and SQLite PIT/concurrency` | `P1-09`..`P1-14`、`P1-21`（SQLite 降级 stale、K 线余量、跨年日历、增量 Pack `conflict_checked`、CSIndex 成分关闭与 PIT 分区、`MIGRATE_LOCK` + `atomic_backup_to`、`report.rs` 离线夹具修正） |
| `d1d290a` | `fix(research): tighten compass bar/PE/walk-forward rules and financial fetch integrity` | `P1-15`..`P1-20`（MACD 收盘完整性、PE 无效日排除、季度非重叠 `horizon`、移除实时 `meta.total_shares` 回填、schema v3 下 `total_assets` 与代理负债率、分红缺失 `COALESCE` 保留） |
| `b473d7d` | `fix(ui): fix AI editor binding, T3 focus/detail boundaries, responsive cards, and web runtime parity` | `P0-01`、`P1-06`..`P1-08`（`bindAiEditor(editor)`、SSE50 选择器外置与焦点归还、`#detail-panel` 清理与 `#etf-verify` 作用域、`.sse50-fact*`/`.hs300-*`/`.check-item.with-action` 样式、web 适配对齐） |
| 本提交 | `docs(acceptance): sync docs and record P0/P1 audit remediation acceptance` | 同步 `README.md`、`CHANGELOG.md` `[Unreleased]`、`docs/PLAN.md` §13、`docs/AGENT_MEMORY.md`、`installer/UPDATE_SIGNING.md`、`installer/payload/README.txt` 与本验收记录 |

## 3. 全量门禁验证（隔离 `$env:APPDATA`）

执行命令：

```powershell
$iso = "D:\Desktop\code\just a demo\ashare-quant-tauri\src-tauri\target\test-tmp\appdata-step1"
New-Item -ItemType Directory -Path $iso -Force | Out-Null
$env:APPDATA = $iso
powershell -NoProfile -ExecutionPolicy Bypass -File "D:\Desktop\code\just a demo\ashare-quant-tauri\scripts\test.ps1" -Smoke -NodePath "C:\Users\31948\.dsh\tools\node-shim\node.cmd"
```

关键输出：

- 版本一致性检查（`installer/check_versions.ps1`）：`OK`（`1.5.2` / `1.5.2.0`）
- Profile 守卫：`CARGO_PROFILE_GUARDS_OK`
- 隐藏 PowerShell 静态守卫：`NO_HIDDEN_POWERSHELL_OK`
- 原生安装助手构建：`cargo build --offline --locked --bin shisui-setup-helper` 通过
- 安装器自检（全部 7 项）与路径守卫：`C2_SELFTEST_OK`、`UPDATEVIEW_SELFTEST_OK`、`C2_MANIFEST_SELFTEST_OK`、`C2_RETIRE_SELFTEST_OK`、`C2_CONFLICT_SELFTEST_OK`、`SETUP_FLOW_SELFTEST_OK`、`RELEASE_CHAIN_SELFTEST_OK`、`PATH_GUARD_OK`
- Rust Lint：`cargo clippy --offline --locked --all-targets -- -D warnings` 退出码 `0`
- Rust 单测：`cargo test --offline --locked`
  - `shisui`（`src/main.rs`）：**568 passed; 0 failed; 1 ignored**
  - `shisui-setup-helper`：**10 passed; 0 failed; 0 ignored**
- 前端语法与模型测试：11 个 `node --check` 全部通过；10 个 `node --test` 套件合计 **205 passed; 0 failed**
- 入口冒烟：
  - `SMOKE_EXE D:\Desktop\code\just a demo\ashare-quant-tauri\src-tauri\target\debug\shisui.exe sha256=e995f4b6657f900dc07a978f60696f4df9cdbf4102ea4df2484ba42e9a173af1`
  - `VERSION_INFO_OK 1.5.2`、`SERVE_NO_DATA_DIR_REJECTED`、`SERVE_REAL_APPDATA_REJECTED`、`SERVE_DATA_DIR_IN_USE_OK`、`SERVE_SECURITY_HEADERS_OK`、`SERVE_UNAUTHORIZED_401_OK`、`SERVE_FORBIDDEN_ORIGIN_403_OK`、`SERVE_UNCHECKED_SAVE_REJECTED`、`SERVE_HOLDINGS_CAS_OK`、`SERVE_QUOTE_SHORT_CACHE_5_OK`、`COMPASS_NOT_RUN_OK`、`COMPASS_INVALID_OK`、`COMPASS_LEGACY_INVALID_OK`、`COMPASS_VALID_OK`、`SERVE_REAL_CONNECTION_CAP_OK`、`SERVE_REAL_HEADER_TIMEOUT_OK elapsed=10.0s`
  - **`SMOKE_OK`**、**`TEST_OK`**

## 4. 明确 `NOT_RUN` 与边界

- **真实 Tauri / WebView2 GUI 点检与截图**：未启动含本批改动的桌面 GUI；上证50 新页签交互与桌面 CSV 确认导入写盘仍为 `NOT_RUN`。
- **真实 NSIS `/S`、`/UPDATEVIEW`、跨版本升级、卸载、回滚与第二用户矩阵**：未在隔离 Windows VM 执行，保持 `NOT_RUN`。
- **真实公网供应商联调**：本批所有在线接口改动仅通过离线夹具与本地 loopback 测试验证，公网实盘联调为 `NOT_RUN`。
- **P2（17 项）/ P3（7 项）审查发现**：本批未处理，留待下一步按顺序执行。
- **`docs/PLAN.md` §8（11 项 `[ ]`）与账本 `A-01`**：按既定约束保持未勾选/原状态。
