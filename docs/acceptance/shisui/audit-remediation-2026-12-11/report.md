# 拾穗（Shisui）全面审查问题修复与前端深度美化验收报告

- **日期**：2026-12-11
- **分支与工作树**：`feat/audit-remediation-polish`（`.worktrees/audit-remediation-polish`，基线 `main` @ `2fd739c`）
- **版本**：`1.4.0` + `version.4th = 10`（`1.4.0.10`，全程未改动）
- **状态**：`VERIFIED_WITH_SANDBOX_NOTES`

## 1. 提交记录（按 Task 顺序）

- `ad5e566` `docs(superpowers): add audit remediation and UI polish spec & plan`
- `cda9e39` `fix(security): harden backend paths, picker whitelist, and bounded reads`（Task 1）
- `335c5f0` `fix(security): harden AI endpoints, bounded responses, and serve isolation`（Task 2）
- `89c1c05` `fix(update,calendar): harden update lock/version bounds and unify UTC+8 dates`（Task 3）
- `92a6d34` `fix(core): harden financial bounds, thread joins, negative cost, and percentile/compass speed`（Task 4）
- `28d3ba8` `fix(security): harden frontend XSS escaping, bridge token cleanup, and web-adapter parity`（Task 5）
- `5309ff0` `fix(frontend): resolve concurrency races, negative cost parity, chart lifecycle, and a11y contracts`（Task 6）
- `8243354` `fix(css): resolve clipping, sticky gap, dark contrast, breakpoints, reduced-motion, and dead rules`（Task 7）
- `252ba93` `style(ui): refine Songti ledger visual craft and paper-and-ink ECharts theme`（Task 8）
- `d34cfd2` `fix(installer): enforce 4-part version consistency, strip trailing slashes, and purify selftests`（Task 9）
- `a6a8ded` `chore(ci): harden smoke checks, test script flags, and license verification`（Task 10）
- `7d6ccf5` `docs: synchronize user manual, design system, UX contract, plan history, and license notices`（Task 11）
- `4c512ab` `fix(review): address final whole-branch review findings`（终审修复波）

## 2. 实测验证结果（均在最终代码与文档修复提交 `4c512ab` 后执行）

| 验证项 | 命令 / 方式 | 实测结果 |
| --- | --- | --- |
| Rust Clippy | `cargo clippy --manifest-path src-tauri/Cargo.toml --offline --locked --all-targets -- -D warnings` | **通过**（退出码 `0`，0 告警） |
| Rust 非沙箱限制单测 | `cargo test --manifest-path src-tauri/Cargo.toml --offline --locked -- --skip serve::` | **453 通过 / 0 失败 / 1 忽略**（耗时 `7.85s`；`verifies_generated_manifest_from_env` 为既定 ignore） |
| 前端 JS 语法检查 | `node --check` 遍历 `src/*.js`（11 个文件，`BypassSandbox: true`） | **11/11 通过**（退出码 `0`） |
| 前端 Node 单元测试 | `node --test tests/*.test.js`（8 个测试文件，`BypassSandbox: true`） | **164 通过 / 0 失败 / 0 跳过**（耗时 `466.48ms`） |
| 版本一致性检查 | `.\installer\check_versions.ps1` | **通过**（`1.4.0` / `version.4th = 10` / `1.4.0.10`） |
| 安装器与发布路径自检 | 7 个 `installer/*_selftest.ps1`（`-NonInteractive`）+ `Test-ReleasePathGuard` | **全部通过**（`INSTALLER_ALL_OK`，零跳过） |
| 浏览器真实渲染与布局抽检 | 无头 Edge 1280×820 / 980×640 / 600×800（深/浅双主题，静态 HTTP 演示态） | **通过**：总览深/浅主题、研判 ECharts 曲线、罗盘 3 折叠区、设置模型卡 `overflow: visible`、持仓 `980×640` 首屏预算（表头 `280.17` / 首行 `316.17`）、`600×800` 无横向溢出、`[data-theme="light"] --card-shadow` 均实测正常 |

## 3. 受限与未在沙箱实机运行项（`NOT_RUN`）

- **`serve::tests` / `serve::win_peer::tests` 与 `smoke_release.ps1` HTTP 端到端链路**：Windows 沙箱阻塞 `GetExtendedTcpTable` 对端 PID 查询，导致 10 项 `serve::*` 用例与 `smoke_release.ps1` 在 `GET /` 后预期返回 `403`（`SERVE_NO_DATA_DIR_REJECTED`、`VERSION_INFO_OK 1.4.0.10`、`SERVE_DATA_DIR_IN_USE_OK` 已实测通过）。需在无沙箱宿主机或 GitHub Actions `windows-latest` CI 验证。
- **NSIS `makensis.exe` 编译与真实安装器端到端**：32 位 `makensis.exe` 在沙箱中报错（无效的系统 DLL 重定位）未能启动；`setup.nsi` 经静态校验与全部 7 项自检通过，实机编译需在常规宿主机运行 `installer/build_release.ps1`。
- **`scripts/test.ps1` 单命令串联**：因当前工具沙箱中 `node.cmd` 需 `BypassSandbox: true` 而 Rust `build_script_build` 在 `BypassSandbox: true` 下会触发 `0xc0000142`，本报告分别在各自兼容模式（与直接指定 `node.exe`）下完成等价全量验证。
