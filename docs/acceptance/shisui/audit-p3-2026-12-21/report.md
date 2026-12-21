# 全面审查 P3 修复验收报告（2026-12-21）

- **日期**：2026-12-21
- **版本**：保持 `1.5.3`（`installer/version.4th = 0`，PE `1.5.3.0`，Web `1.5.3-web`；未升版、未发布、未推送）
- **基线**：`c88bc5c`（`v1.5.3` 发布及用户实机 1.5.2→1.5.3 升级验收提交；`origin/main = ba45fba`）
- **范围**：全面审查剩余 7 项 P3（`P3-01`..`P3-07`），不改 `src-tauri/Cargo.toml` / `src-tauri/Cargo.lock`，不改 `docs/PLAN.md` §8（11 项保持 `[ ]`）与欠账账本 `A-01`。

## 1. 提交清单（按主题拆分）

1. **P3-A（`88134ae`）**：`fix(security): clean stale update staging exes, harden serve/winutil unsafe bounds, and make key/publish atomic`
   - `P3-01`：`src-tauri/src/core/update.rs` 新增 `cleanup_stale_staging_in`（在 `check()` 入口按白名单文件名规则清理历史 `ShisuiUpdateAgent-<32hex>.exe` 与 `Shisui-Setup-<32hex>.exe` 常规文件，并补单测）；`src-tauri/src/bin/shisui-setup-helper/update_agent.rs` 在读校验失败时清理暂存包。
   - `P3-02`：`src-tauri/src/serve.rs` 新增 `single_utf8_header` 拒绝重复或非 UTF-8 `Host`/`Origin`（补单测）；`connection_owner_pid` 改用 `std::mem::offset_of!` 与长度边界校验消除空 TCP 表越界引用 UB；`src-tauri/src/main.rs::app_status` 在 `data_dir_overridden()` 下跳过宿主机 `schtasks_query()`。
   - `P3-03`：`src-tauri/src/bin/shisui-setup-helper/winutil.rs` 改用 `std::ptr::read_unaligned` 读取 `VS_FIXEDFILEINFO`；`installer/publish_update.ps1` 强制校验 64 位十六进制 `helper_exe_sha256` 并捕获 `AbandonedMutexException`；`installer/init_update_signing.ps1` 先生成并校验临时密钥文件及 ACL 后再原子替换目标文件。
2. **P3-B（`537da70`）**：`fix(core): harden P3 AI/CLI/data diagnostics and frontend accessibility guards`
   - `P3-04`：`ai_models.rs` 改用 `BTreeSet` 去重排序；`ai_providers.rs` 在编辑已有档案复用旧 Key 时按最终有 Key 状态重跑 `validate_ai_target`（补单测）；`quota.rs` `mask_email` 无 `@` 时改用 `mask_github_login` 且对 OpenCode Key `.trim()`（补单测）；`main.rs` `TASK_OP_IN_PROGRESS` 引入 RAII `TaskOpGuard`；`cli.rs` `--version-info` 拒绝 `-` 开头参数当作路径（补单测）。
   - `P3-05`：`valuation.rs` 对 `Status::Stale` PE 写入 `reason = "DATA_STALE"`、冲突抹掉唯一共同日返回 `SPREAD_DATE_CONFLICT`、摘要优先判断 `breadth_stale`（补单测）；`report.rs` Section 七保留 `origin`/`reason`；`data/http.rs` 新增 `ensure_ok_status` 拒绝 `status >= 300`（补单测）；`data/macro_feeds.rs` 宽基快照传入 `core_date`；`data/kline.rs` 对收盘价与成交量增加 `is_finite()` 校验；`holdings_import.rs` 对 `amount / shares` 换算单价增加 `is_finite()` 校验并拒绝溢出（补单测）。
   - `P3-06`：`src/app.js` 补齐 `watchSystemTheme` `try/catch`、持仓加载/错态调用 `disposePanelChart()`、非详情弹层跨 1280px 缩窄清理 `state.detailCode`、研判错误堆栈与复制经 `redactDiagnosticText` 脱敏、外观面板切换后焦点归还、AI 编辑器校验 `aria-invalid`/`aria-describedby`、`#btn-toggle-task` 忙态防双击、`#btn-about-open-data` 错误改写 `#diagnostics-status`、`closeSheet()` 复位 `state.closeChoiceOpen`；`tests/view-guard.test.js` 新增 P3-06 回归测试。
3. **P3-C（本提交）**：`docs(acceptance): fix broken links/path leaks, sync docs, and record P3 remediation`
   - `P3-07`：`src-tauri/src/core/compass.rs` 对齐 10 年 PE 窗口说明与蛋卷许可常量 `LICENSE_DANJUAN`；更新 `UX-CONTRACT.md`、`DESIGN.md`、`README.md`、`PRODUCT.md`、`installer/payload/README.txt` 与 `docs/PLAN.md`（T5 状态、`%APPDATA%\ashare-quant\shisui.db` 反斜杠与 92 行一致）；修复 6 处 Markdown 断链并脱敏 2 处历史报告中的开发者本机路径；同步 `CHANGELOG.md` `[Unreleased]` 与本验收报告。

## 2. 全量隔离门禁结果

在隔离 `$env:APPDATA`（`src-tauri\target\test-tmp\p3-full-appdata`，测试结束后自动清理；未触碰真实 `%APPDATA%\ashare-quant`）下执行完整门禁：

```powershell
powershell -NoProfile -NonInteractive -ExecutionPolicy Bypass -File scripts\test.ps1 -Smoke -NodePath "<local-node-path>"
```

- **退出码**：`0`（耗时 1m18s）
- **版本一致性（`installer/check_versions.ps1`）**：`OK`（`1.5.3` / `1.5.3.0` / `1.5.3-web`）
- **静态与合规守卫**：
  - `CARGO_PROFILE_GUARDS_OK`
  - `NO_HIDDEN_POWERSHELL_OK`
  - `LICENSE_COMPLETENESS_OK`
  - `PATH_GUARD_OK`
- **7 项安装器自检**：`C2_SELFTEST_OK`、`UPDATEVIEW_SELFTEST_OK`、`C2_MANIFEST_SELFTEST_OK`、`C2_RETIRE_SELFTEST_OK`、`C2_CONFLICT_SELFTEST_OK`、`SETUP_FLOW_SELFTEST_OK`、`RELEASE_CHAIN_SELFTEST_OK`
- **Rust Clippy**：`cargo clippy --offline --locked --all-targets -- -D warnings` 0 警告通过
- **Rust 单元测试**：
  - `shisui`：**593 passed; 0 failed; 1 ignored**
  - `shisui-setup-helper`：**16 passed; 0 failed**
  - 合计：**609 passed; 0 failed; 1 ignored**
- **前端检查与 Node 测试**：11 个 `node --check` 通过；10 个测试套件合计 **210 passed; 0 failed**
- **运行入口冒烟（`scripts/smoke_release.ps1`）**：
  - `SMOKE_EXE`：`src-tauri\target\debug\shisui.exe`，SHA-256 `42118182f1d1064b3b546303d662d48ac419c3207fb413c9e023324520ab49c9`
  - `VERSION_INFO_OK 1.5.3`、`SERVE_NO_DATA_DIR_REJECTED`、`SERVE_REAL_APPDATA_REJECTED`、`SERVE_DATA_DIR_IN_USE_OK`、`SERVE_SECURITY_HEADERS_OK`、`SERVE_UNAUTHORIZED_401_OK`、`SERVE_FORBIDDEN_ORIGIN_403_OK`、`SERVE_UNCHECKED_SAVE_REJECTED`、`SERVE_HOLDINGS_CAS_OK`、`SERVE_QUOTE_SHORT_CACHE_5_OK`、`COMPASS_*_OK`、`SERVE_REAL_CONNECTION_CAP_OK`、`SERVE_REAL_HEADER_TIMEOUT_OK elapsed=10.0s`
  - **`SMOKE_OK`** / **`TEST_OK`**

## 3. 未纳入本批与 NOT_RUN 说明

| 项目 | 状态 | 说明 |
| --- | --- | --- |
| 自定义 `--data-dir` 凭据 DPAPI/单用户 ACL 迁移（P3-04 延伸） | 延后 | 涉及磁盘格式/兼容性与迁移回滚设计，不适合在 P3 小修中隐式变更；默认 `%APPDATA%` 受当前用户目录 ACL 保护。 |
| 腾讯 K 线成交量手/股实盘口径复核（P3-05 延伸） | `NOT_RUN` | 需实盘公网行情对照，本批仅补 `is_finite()` 防护，未盲改乘数。 |
| 重复证券代码导入语义（`B-17`） | 待拍板 | 涉及产品交互（阻断人工处理 vs 加权合并 vs 末行覆盖提示），不擅自更改，交由用户确认后再实施。 |
| 真实 Tauri/WebView2 GUI 交互与读屏焦点复核 | `NOT_RUN` | 仅通过 Node `vm` 沙箱与静态检查覆盖，未启动真实桌面 GUI 录制截图。 |
| 隔离 Windows VM 安装/升级/卸载/回滚矩阵 | `NOT_RUN` | 无隔离 VM 环境；单机实测见 `1.5.3-2026-12-21/report.md` §6。 |
| 推送至远端 / 发布新版本 | 未执行 | 按约束等待用户明确确认后再决定是否推送或合并到下次发布。 |
