# 全面审查 P2 修复批验收记录（2026-12-20）

## 1. 基线与发布边界

- 项目：拾穗 / Shisui（`ashare-quant-tauri`）
- 基线提交：`87dedc6`（P0+P1 验收提交；`origin/main = eff7716`）
- 当前代码提交：`d9de6b8`（本验收/文档提交前最新代码提交）
- 版本：`1.5.2`（`installer/version.4th = 0`，安装器/PE 四段 `1.5.2.0`，Web 预览 `1.5.2-web`）；本批**未修改版本号、`src-tauri/Cargo.toml`、`src-tauri/Cargo.lock`**
- 远端与发布状态：**全部为本地提交，未执行 `git push`、未执行 `publish_update.ps1`、未建 tag / GitHub Release**；真实安装版与真实 `%APPDATA%\ashare-quant` 未触碰

## 2. 提交拆分（17 项 P2：6 个代码提交 + 1 个文档/验收提交）

| 提交 | 说明 | 覆盖范围 |
| --- | --- | --- |
| `274a2ed` | `fix(security): harden OCR bounds, SSRF parser, serve peer drop, explorer path, and exclusive lockfile` | `P2-01`..`P2-07`（OCR release 禁回退 `CARGO_MANIFEST_DIR`、单句柄有界读取与格式白名单/`image::Limits`；`report_target_within` 前置 UNC/设备路径拒绝；`--serve` `!same_user` 立即断开与 `Connection: close`；`%SystemRoot%` 绝对路径解析；SSRF IPv6 过渡网段/混淆主机/严格 authority；`ServeDataDirLock` 独占 `.serve.lock`） |
| `f01eb83` | `fix(installer): close conflict reparse gap, non-blocking NSIS dialogs, PID-safe update wait, and Settings Enabled XML` | `P2-08`..`P2-11`（`conflict_check.rs` 前置 `symlink_metadata` 与 `read_dir` 错误传递；NSIS `MUI_PAGE_CUSTOMFUNCTION_LEAVE` 与静默卸载 `/SD IDOK`/去死分支；`update_agent.rs` PID 句柄校验映像路径与 15s `--version-info` 超时、`/UPDATEVIEW` `DetailPrint`；`task_migrate.rs` 与 `main.rs` 仅读取 `<Settings><Enabled>`） |
| `9b2ecf6` | `fix(research): tighten HS300 PIT/announcements, compass/ETF staleness, and research/SSE50 guards` | `P2-12`..`P2-14`（HS300 权重/份额 `cutoff`、公告 SQL 排序截断、`prev.provisional`/`prev.unit` 与跨年日历；罗盘 `<= eval_date`、过时检查、`difference.is_finite()`、独立 `ah_premium_pct` ID；研报禁用词 `"无"` 边界、快照归一化与空日期守卫、`financial_fetch` `org_type`、SSE50 拒绝负负债与负每股分红） |
| `02cc2a5` | `fix(data): wire eastmoney kline fallback, unify PE/cost semantics, and harden breadth/pack rollback` | `P2-15`（`routed_kline_uncached` 接入 `"eastmoney"`；breadth 拒绝空/非法日期；`csindex_pe_{code}` 独立缓存键并保留 `compass/analysis/real_data.rs` 调用，组合审阅与日报改用 `index_pe_series_for`；空 `margin.as_of` 不入包并记缺口；`pack::rollback` 单调回退；`import_pack_to_db` 财报 `disclosed_at >=` 保护并同步 `stock_financials_versions`；日报显式披露正成本口径与零/负摊薄成本差异，保留 `92a6d34` 组合汇总负摊薄成本口径） |
| `7432e1a` | `fix(ui): fix research status/chart/sheet-actions/loading states and harden test/CI gates` | `P2-16`..`P2-17`（研判 `#research-status-slot`、`writeReadOnlyHtml` `onBeforeWrite` 保护 `idxChart`、`#update-sheet-body`/`#ai-body` 补 `.sheet-body`、`setImportControlsDisabled` 保留 `!IS_TAURI` 禁用 `#btn-pick`、HS300/SSE50 `finally` 复位 `loading` 与 `syncMsg`/忙态；`report.rs` 隔离日历与固定日期；新增 `scripts/check_licenses.ps1`；CI 移除 `-SkipRealAppData` 并隔离 `$env:APPDATA`；`check_versions.ps1` 校验 `1.5.2-web`；`contract-sync.test.js` 校验成员 `.invoke(...)`；7 个安装器自检 `try/finally` 与实测 `setup.nsi` 归属块；`install_ops.rs` 增补 `uninstall_manifest` 单测；SSE50 `vm` 运行时测试） |
| `d9de6b8` | `fix(test): walk InnerException chain for SocketException in smoke TCP probes` | `P2-17` 实测修正（`scripts/smoke_release.ps1` 逐层解包 `IOException` 查找 `SocketException` 预期断连码，避免误判失败或吞掉非预期异常） |
| 本提交 | `docs(acceptance): sync docs and record P2 audit remediation acceptance` | 同步 `README.md`、`CHANGELOG.md` `[Unreleased]`、`docs/PLAN.md` §13 与本验收记录 |

## 3. 端到端全量门禁验证（隔离 `$env:APPDATA`，基于 `d9de6b8`）

执行命令（`$env:APPDATA` 指向隔离临时目录 `src-tauri\target\test-tmp\final-appdata`，验收完成后已清理）：

```powershell
powershell -NoProfile -NonInteractive -ExecutionPolicy Bypass -File scripts\test.ps1 -Smoke -NodePath <node>
```

完整单次连续运行结果：

- 版本一致性检查（`installer/check_versions.ps1`）：`OK`（`Cargo`/`tauri.conf`/`setup.nsi` `1.5.2` / `1.5.2.0`、`web-adapter.js` 与 `web-fixtures.js` `1.5.2-web`、侧栏动态）
- Profile 守卫：`CARGO_PROFILE_GUARDS_OK`
- 隐藏 PowerShell 静态守卫：`NO_HIDDEN_POWERSHELL_OK`
- 许可证完整性检查（`scripts/check_licenses.ps1`）：`LICENSE_COMPLETENESS_OK`
- 原生安装助手构建：`cargo build --offline --locked --bin shisui-setup-helper` 通过
- 全部 7 项安装器自检与路径守卫：`C2_SELFTEST_OK`、`UPDATEVIEW_SELFTEST_OK`、`C2_MANIFEST_SELFTEST_OK`、`C2_RETIRE_SELFTEST_OK`、`C2_CONFLICT_SELFTEST_OK`、`SETUP_FLOW_SELFTEST_OK`、`RELEASE_CHAIN_SELFTEST_OK`、`PATH_GUARD_OK`（`target\test-tmp` 无自检残留目录）
- Rust Lint：`cargo clippy --offline --locked --all-targets -- -D warnings` 退出码 `0`
- Rust 单测：`cargo test --offline --locked`
  - `shisui`：**586 passed; 0 failed; 1 ignored**（28.61s）
  - `shisui-setup-helper`：**16 passed; 0 failed; 0 ignored**（0.17s）
- 前端语法与模型测试：11 个 `node --check` 全部通过；10 个 `node --test` 套件合计 **209 passed; 0 failed**
  - `holdings-model` 46、`research-model` 42、`view-guard` 37、`render-boundary` 12、`ai-providers-model` 13、`web-import-model` 19、`layout-model` 9、`bridge` 8、`update-ui` 6、`contract-sync` 17
- 入口冒烟（`scripts/smoke_release.ps1`）：
  - `SMOKE_EXE src-tauri\target\debug\shisui.exe sha256=4ffe0e5187a752495a1d6d8da7f2495e1c1176a3df9dce7733c5cadba76db0a9`
  - `VERSION_INFO_OK 1.5.2`、`SERVE_NO_DATA_DIR_REJECTED`、`SERVE_REAL_APPDATA_REJECTED`、`SERVE_DATA_DIR_IN_USE_OK`、`SERVE_SECURITY_HEADERS_OK`、`SERVE_UNAUTHORIZED_401_OK`、`SERVE_FORBIDDEN_ORIGIN_403_OK`、`SERVE_UNCHECKED_SAVE_REJECTED`、`SERVE_HOLDINGS_CAS_OK`、`SERVE_QUOTE_SHORT_CACHE_5_OK`、`COMPASS_NOT_RUN_OK`、`COMPASS_INVALID_OK`、`COMPASS_LEGACY_INVALID_OK`、`COMPASS_VALID_OK`、`SERVE_REAL_CONNECTION_CAP_OK`、`SERVE_REAL_HEADER_TIMEOUT_OK elapsed=10.0s`
  - **`SMOKE_OK`**、**`TEST_OK`**

## 4. 明确 `NOT_RUN` 与边界

| 项目 | 原因 | 所需条件 | 风险 |
| --- | --- | --- | --- |
| 真实 Tauri / WebView2 GUI 交互与视觉截图 | 本批仅运行离线 Node/VM 与 `--serve` 冒烟 | 可用交互桌面运行最新构建 | 弹层粘性底栏、焦距切换与宽窄屏排版需人工复核 |
| 真实 NSIS `/S` 与 `/UPDATEVIEW` 安装/升级/卸载/第二用户矩阵 | 未运行安装器、未触碰注册表或真实安装目录 | 隔离 Windows VM 与签名安装包 | 真实文件锁/计划任务/跨目录行为仍待实机确认 |
| 真实公网行情/估值/财报供应商联调 | 禁止在线测试干扰或依赖外部可用性 | 可控联网验收环境 | 上游字段/限流变动可能仍需运行时观察 |
| 更新签发、`git push`、CI 云端复跑与发布 | 需用户明确确认后执行（Step 3） | 用户授权 push / 发布指令 | 本地 commit 尚未触发 GitHub Actions 复验 |
| 剩余 7 项 P3 审查发现 | 按顺序先完成 P0+P1 与 P2，P3 暂缓 | 后续按需排期 | 低风险边界与文档微调待后续处理 |

## 5. 约束核对

- `src-tauri/Cargo.toml` 与 `src-tauri/Cargo.lock` 相对 `eff7716` 零改动。
- `docs/PLAN.md` §8（11 项 `[ ]`）与账本 `A-01` 状态保持未改动。
- 真实 `%APPDATA%\ashare-quant` 与已安装程序目录未触碰。
